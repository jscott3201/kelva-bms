---
title: Run the node and stop it
description: Start the node from its configuration file, see that it works, and stop it without leaving a value on the equipment.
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

4. Wait for the line `the node runs`. It names the address of the API.
5. [Read a point](/api/read-points-and-follow-the-stream/#read-a-point) to see that its values arrive.

The device need not be there when the node starts. The node asks for it again until it answers.

## Stop the node

**What this changes in the building:** the node releases every value that it holds. The equipment then follows the next
priority that has a value on the device. A value that somebody else wrote in the meantime stays.

1. Press Ctrl+C, or send `SIGTERM` to the process.
2. Wait for the line `the node has stopped`. This takes a second or two when the device answers, and 60 seconds at most.
3. Look at `claims_left` in that line. `0` means that nothing is left on the equipment.

A value stays when the device does not answer within 30 seconds. The log has a line with its point, and the next start
releases it.

Do not send the signal twice. The second one ends the node at once, and its values stay on the equipment until the next
start.

| Exit code | Meaning |
| --- | --- |
| 0 | You stopped the node, and the store knows of every value that is left. |
| 1 | The node did not start, a part of it failed, or the stop was not in order. The log says why. |
| 2 | There was no file to read, or the command was wrong. |

## After a loss of power

A value that the node wrote stays on the equipment when the node ends without a stop. The next start finds it in the
store and looks at the device first:

- After a restart of the machine, the node releases the value.
- If only the node ended, the value stays until its time is over or you stop the node.
- If somebody else wrote another value in the meantime, the node leaves that one alone.

Systems other than Linux do not tell the two apart. There the node releases the value in both cases.

## Read the log

The log goes to standard error, with one line for each event. Times are in UTC. A part has a line at the start and one
each time that its state changes.

| Line | What it tells |
| --- | --- |
| `network` | Whether the BACnet/IP port is open: `starting`, `up`, `degraded` or `down`. |
| `device` | Whether the device answers: `not asked`, `online`, `offline`, or `replaced` by another device. `points_down` counts the points without a usable answer. |
| `fault rule` | Whether the rule runs and its events are stored. `storage="file is gone"` means that the store was moved or deleted. |
| `ledger` | `open` counts the values that the node holds. `orphans` counts values at the node's priorities that it has no record of. |
| `the ledger cannot store` | The disk is full or the store is gone. The node takes no new command, and releases work all the same. |
| `a part ended without being asked` | A part of the node failed. The node stops in order and ends with 1. |

## When the node does not start

The line `the node does not start` gives the cause:

| Cause | What to do |
| --- | --- |
| `it cannot take the port of its API` | Another program has the address. Stop it, or change `address` in `[api]`. |
| `another node has the store open` | Two nodes cannot share a store. Stop the other one, or give this one a `path` of its own. |
| `the store cannot be locked` | The folder of the store is not there, or the node may not write in it. |
| `the store cannot be opened` | The file belongs to another program, is damaged, or the disk is full. |
