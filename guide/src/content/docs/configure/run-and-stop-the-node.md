---
title: Run the node and stop it
description: Start the node from its configuration file, see that it works, stop it, and check what it left on the equipment.
sidebar:
  order: 3
---

You run the node from its configuration file. When you stop it, it first releases every value that it holds on the
device.

:::caution[For the simulator only]
There is no sign-in yet, so this version is for the simulated building and not for a real one. Any program on the
same machine can command a point.
:::

## Run the node

**What this changes in the building:** the node reads every point each 5 seconds. It writes nothing by itself. If it
left a value on the device the last time, it may [release that value now](#after-a-loss-of-power).

1. [Write the configuration file and check it](/configure/write-the-configuration-file/). The node does not start from a
   file that the check refuses.
2. Make the folder that `path` in `[store]` names. The user that runs the node must be able to write there.
3. Start the node as a user of its own. It does not run as root:

   ```bash
   target/debug/kelva-node --config node.toml
   ```

4. Wait for the line `the node runs`. A line shortly before it, `the API listens`, has the address of the API in `api`.
5. [Read a point](/api/read-points-and-follow-the-stream/#read-a-point) to see that its values arrive.

If the line `the node runs` does not come, see [When the node does not start](/configure/when-the-node-does-not-start/).

The device need not be there when the node starts. The node asks for it again until it answers.

### Why the node does not command a real device

This version reads a device on a real network, and writes nothing to it. A command to a point there is
[refused](/api/command-a-point/#if-a-command-is-refused) with `not_on_loopback`, and no setting changes that. There are two
reasons:

- There is no sign-in yet, so the node cannot know who sends a command.
- Commands are not finished for equipment that somebody depends on. If the node crashes right after somebody released a
  value, its disk may not have the release yet. The next start then does not know of it, and keeps the value if the device
  still has it.

Commands do work on a [simulated device](/develop/run-the-node-against-the-simulated-device/) on the same machine.

### Under systemd

The node tells systemd how it does, if its unit has `Type=notify` or `WatchdogSec`. You set nothing for that in the node:
systemd names its socket in the variable `NOTIFY_SOCKET`. With `Type=simple` and no `WatchdogSec`, systemd gives the node no
socket, so it hears nothing and does not notice a node that hangs.

The unit will come with the Debian package, which is not out yet. If you write one yourself, use `Type=notify` and set
`WatchdogSec` to 15 seconds. With a much shorter time, such as 1 second, systemd ends a node that is well. Let systemd also
[wait long enough for a stop](#how-long-a-stop-takes).

- **The start:** systemd counts the node as started when every part of it runs and the API listens. The node asks for more
  time before each step, so a slow disk does not cut the start off.
- **While it runs:** the node sends a sign of life every second. The signs end when a part hangs that the node cannot go on
  without. The node then [ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself), and if that
  hangs as well, systemd ends it. Its values stay on the equipment until the next start. An API or another service that
  fails does not end the signs.
- **The stop:** the node asks for more time until it has released its values, for as long as
  [a stop may take](#how-long-a-stop-takes).

The log has one of these lines when something is different:

| Line | What it means |
| --- | --- |
| `no service manager is told how the node does` | At `INFO`, nobody has given the node a socket: you started it in a terminal, or its unit has `Type=simple` and no `WatchdogSec`. At `WARN`, `NOTIFY_SOCKET` has a name that the node cannot use. The node runs in both cases. |
| `a message to the service manager does not get through` | The socket is full or gone. The node runs on and tries again every second. A line says when the messages get through again. |

### What a start does with a changed file

The store keeps the site as numbered versions, the site revisions. Each has the network, the device, the points, the
fault rule and the time zone. The node always runs by the newest one.

At each start the node compares the site in the configuration file with that revision. If the file says something else, the
node publishes it as the next revision and runs by it. If the file says the same, it publishes nothing, also when a comment
or the order of the keys has changed.

No revision has `interface` and `port` of `[network]`, `[level_table]`, `[allow_list]`, `[store]` and `[api]`. For these
the node goes by the file of this start. When it changes who may command what, that has an
[entry of its own](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop) in the store.

To see before a restart what the start would publish,
[check the file](/configure/write-the-configuration-file/#see-what-a-start-would-change). The node can go on meanwhile.

To take a change back, [stop the node](#stop-the-node), put the old file in its place and start the node again. It publishes
the old site as a new revision. The revisions before stay in the store.

The time zone is the exception. If the old file does not name one, the site keeps the zone that came after it. Write the
former zone into `time_zone` in `[site]` as well. It was `Etc/UTC` if no file had named one before.

## Stop the node

**What this changes in the building:** the node releases every value that it holds. The equipment then follows the next
priority that has a value on the device. A value that somebody else wrote in the meantime stays.

1. Press Ctrl+C, or send `SIGTERM` to the process.
2. Wait for the line `the node has stopped`. [How long that takes](#how-long-a-stop-takes) depends on the device.
3. Look at `claims_left` in that line. `0` means that, as far as the node knows, no command of its own is left on the equipment.
   [A value that the node does not count as its own](#a-value-that-the-node-does-not-count-as-its-own) can still be there.
4. If it is not `0`, look for the lines with `a claim`. Each one names a point that may still hold a value of the node.

A command that still waits for its turn when the API is over writes nothing. The log has `a write is refused` with the
`rule` `part_ended`, but the caller may get `outcome_unknown` or no answer. Send the command again with the same key
when the node runs: it is never written twice.

The node also stops when its terminal closes (`SIGHUP`), even if you started it with `nohup`. To keep it running without
a terminal, run it under a service manager.

Do not press Ctrl+C or send `SIGTERM` a second time. If that comes more than a second after the first signal, the node
ends at once. Its values then stay on the equipment until the next start. A terminal that closes during the stop does
not cut it short.

There is one exception. If the node still runs after 5 minutes, its stop hangs, and a second signal is the way to end it.
That can happen after the line [`claims from before the machine started wait no longer`](/configure/read-the-log/).

### What is left after a stop

| `claims_left` | What it means | What to do |
| --- | --- | --- |
| `0` | As far as the node knows, no command of its own is left on the equipment. | Nothing for the node's commands. [A value that the node does not count as its own](#a-value-that-the-node-does-not-count-as-its-own) can still be there. If `unrecorded` is not `0`, see below. |
| A number | So many values may still be on the equipment. | Start the node again when the device answers. It releases them then, or at its next stop at the latest. |
| `"not known"` | The node ended before it read its store, or it could not read its ledger at the end. | Start the node again, and stop it when the line `the node runs` is there. |

No start releases a value on a device that is
[no longer on loopback](/configure/write-the-configuration-file/#device).

`unrecorded` counts values whose last state is not in the store, because the disk did not take it. Put the disk right
and start the node again. Then look at each point that the log names.

A value whose record is damaged also counts as left. The log says `a claim in the ledger cannot be read`. The node never
releases it, so release it on the device yourself. It still counts at every stop until the record is put right.

The last states of the fault rules do not count here. A stop that could not store them ends with 0 all the same when the
rest was in order, and the log has a [line with `last state`](/configure/read-the-log/). It ends with 1 when the
`state writer` itself hung or failed during the stop, or when the thread that runs the rules hung.

#### A value that the node does not count as its own

A point can hold a value at one of the node's priorities that the node does not count as its own. The node never releases
such a value, and `claims_left` does not count it. The node ends with 0 all the same.

It can be a value of the node all the same. That happens, for example, after the store was replaced or when the device
changed the number it was sent.

**What this changes in the building:** when you release such a value, the equipment follows the next priority that has a
value.

1. Look in the log of this run for the lines `a slot of the node holds a value without a claim`. Each one names the `point`,
   the `level` and the `slot`.
2. Find out who wrote the value.
3. Note the value that the device holds at the priority in `slot`.
4. Release it on the device at that priority, if nobody needs it. To undo this, write that value there again.

No such line does not mean that there is no such value. The node reads the priorities of a point where it holds no value
only after a start, a lost device or a command.

To be sure, look on the device at each point of the `allow_list`. If `[allow_list]` or `[level_table]` has changed, look
also at the points and priorities that they had before.

### How long a stop takes

| Situation | Time |
| --- | --- |
| The device answers | About half a second for each value, so about 2 minutes for 250 values. |
| The device is `offline` already | Less than 1 minute. The node tries once more and does not wait for the device. |
| The device stops answering just before the stop | About 1 minute at most. The node goes on until it counts the device as `offline`. |
| The device answers, but releases no value for 20 seconds | The node stops trying after these 20 seconds. |
| The device releases its values slowly | The node stops trying after 3 minutes. |
| The disk does not take the records | 3 minutes. |
| The longest stop, also during the start | About 4 minutes. |

A stop that takes longer than that hangs. The node then ends itself with exit code 3, and the values that are left stay
on the equipment.

If a service manager runs the node, let it wait at least 5 minutes (300 seconds) for the stop. Many wait for a shorter
time by default and then kill the node. Its values then stay on the equipment.

### Exit codes

| Exit code | Meaning |
| --- | --- |
| 0 | You stopped the node, and every part that still ran ended in order. As far as the node knows, no command of its own is left on the equipment, and the store knows that. [A value that the node does not count as its own](#a-value-that-the-node-does-not-count-as-its-own) can still be there. |
| 1 | Every other end: the node did not start, a part of it failed, or a command of the node is left. The last lines of the log say which. |
| 2 | There was no file to read, or the command was wrong. |
| 3 | The node could not go on and ended itself at once. Its values are still on the equipment. [Start it again](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself). |

## After a loss of power

A value that the node wrote stays on the equipment when the node ends without a stop. The next start finds it in the
store and looks at the device first:

- After a restart of the machine, the value stays until the node
  [trusts the clock](/configure/keep-the-clock-and-the-time-zone-right/#keep-the-clock-right), but for 2 minutes at
  most. If the node trusts the clock then, and trusted it when it took the command, the value stays until its time is
  over. Otherwise the node releases it.
- If only the node ended, the value stays until its time is over or you stop the node.
- If somebody else wrote another value in the meantime, the node leaves that one alone.
- If the start is refused, for example because of a mistake in the configuration file, the value mostly stays until a
  start succeeds. A start that is refused late releases it.
  [The last line of the log says which](/configure/when-the-node-does-not-start/#what-a-refused-start-leaves-on-the-equipment).

So a value whose time ran out while the machine was off can stay for up to 2 minutes after the node starts. You can
release it, or write a new one, without waiting. Until the node knows how much time a command has left, the API gives
`null` for it (`left_ms`).

If no time service answers within the 2 minutes, and no clock chip has kept the time, the node releases the value.

Systems other than Linux do not tell the two restarts apart. There the node releases the value in both cases.

## Where to find the rest

These pages say more about a node that runs, and about one that does not:

- [Keep the clock and the time zone right](/configure/keep-the-clock-and-the-time-zone-right/)
  - <a id="keep-the-clock-right"></a>[Keep the clock right](/configure/keep-the-clock-and-the-time-zone-right/#keep-the-clock-right)
  - <a id="why-the-node-uses-that-time-zone-data"></a>[Why the node uses that time zone data](/configure/keep-the-clock-and-the-time-zone-right/#why-the-node-uses-that-time-zone-data)
  - <a id="when-the-site-keeps-its-time-zone"></a>[When the site keeps its time zone](/configure/keep-the-clock-and-the-time-zone-right/#when-the-site-keeps-its-time-zone)
- <a id="when-the-node-does-not-start"></a>[When the node does not start](/configure/when-the-node-does-not-start/)
  - <a id="when-the-store-cannot-be-used"></a>[When the store cannot be used](/configure/when-the-node-does-not-start/#when-the-store-cannot-be-used)
  - <a id="put-back-a-copy-of-the-store"></a>[Put back a copy of the store](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store)
- [When a part of the node fails](/configure/when-a-part-of-the-node-fails/)
  - <a id="when-a-part-fails"></a>[When a part fails](/configure/when-a-part-of-the-node-fails/#when-a-part-fails)
  - <a id="when-the-api-no-longer-answers"></a>[When the API no longer answers](/configure/when-a-part-of-the-node-fails/#when-the-api-no-longer-answers)
  - <a id="when-the-node-ends-itself"></a>[When the node ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself)
- [When a fault rule finds nothing](/configure/when-a-fault-rule-finds-nothing/)
  - <a id="when-a-fault-rule-first-runs"></a>[When a fault rule first runs](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-first-runs)
  - <a id="when-a-fault-rule-goes-on-after-a-short-stop"></a>[When a fault rule goes on after a short stop](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-goes-on-after-a-short-stop)
  - <a id="when-a-fault-rule-is-parked"></a>[When a fault rule is parked](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-is-parked)
  - <a id="when-the-program-of-a-rule-cannot-be-read"></a>[When the program of a rule cannot be read](/configure/when-a-fault-rule-finds-nothing/#when-the-program-of-a-rule-cannot-be-read)
- <a id="read-the-log"></a>[Read the log](/configure/read-the-log/)
  - <a id="follow-a-write"></a>[Follow a write](/configure/read-the-log/#follow-a-write)
  - <a id="why-a-write-ends"></a>[Why a write ends](/configure/read-the-log/#why-a-write-ends)
- <a id="see-what-the-node-uses"></a>[See what the node uses](/configure/see-what-the-node-uses/)
  - <a id="memory"></a>[Memory](/configure/see-what-the-node-uses/#memory)
  - <a id="report-the-memory-of-a-node"></a>[Report the memory of a node](/configure/see-what-the-node-uses/#report-the-memory-of-a-node)
  - <a id="when-the-node-starts-too-often"></a>[When the node starts too often](/configure/see-what-the-node-uses/#when-the-node-starts-too-often)
  - <a id="when-the-flash-wears-out"></a>[When the flash wears out](/configure/see-what-the-node-uses/#when-the-flash-wears-out)
- [What the node keeps](/configure/what-the-node-keeps/)
  - <a id="what-the-store-keeps-of-each-start-and-stop"></a>[What the store keeps of each start and stop](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop)
