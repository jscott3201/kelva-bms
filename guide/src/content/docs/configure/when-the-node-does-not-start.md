---
title: When the node does not start
description: Find the cause in the log, release what is still on the equipment, and put back a copy of the store.
sidebar:
  order: 5
---

This page has a table of causes that keep the node from starting, and says what to do about each. After the table come
the steps for a value that is still on the equipment, and for a copy of the store.

A start can be refused before there is a log. Then the node prints a message that begins with `kelva-node:` and ends.

That happens when it cannot read the configuration file, when the file has a mistake, or when you run the node as root.
It also happens when the system gives the node no thread for its log (`cannot start the log`).
[The check of the file](/configure/write-the-configuration-file/#write-and-check-a-file) shows the mistakes of the file too.

After that, the line `the node does not start` in the log gives the cause:

| Cause | What to do |
| --- | --- |
| `it cannot take the port of its API` | Another program has the address. Stop it, or change `address` in `[api]`. |
| `another node has the store open` | Two nodes cannot share a store. Stop the other one, or give this one a `path` of its own. |
| `the store cannot be locked` | The folder of the store is not there, or the node may not write in it. |
| `the store cannot be opened` | The file belongs to another program, is damaged or has a table of another shape, or the disk is full. The words after the colon say which, and what to do. [What to do with the store](#when-the-store-cannot-be-used) depends on them. |
| `the site configuration in the store cannot be read`, `the node cannot run the site`, or any other cause that names the site or a draft | The configuration file cannot become the site revision that the node runs by. The line says what is in the way and what to do. Do it in that order. A copy of the store comes last, because [you lose something with it](#what-you-lose-with-a-copy-of-the-store). [Such a start releases nothing](#what-a-refused-start-leaves-on-the-equipment): if the last run left a value on the equipment, it stays there until a start gets through. |
| `the start cannot record what the node file says of the allow list, the level table and the commands per minute` | One of these three [has changed](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop), or the store has no record of them yet, and it does not take one now. The cause can also be that the store cannot be read, and then the file need not have changed. The node commands nothing without the record. The words after the colon say what is in the way and what to do. [Such a start releases nothing](#what-a-refused-start-leaves-on-the-equipment): if the last run left a value on the equipment, it stays there until a start gets through. |
| `this start cannot be counted` | The disk is full or fails, or somebody has changed the store. Read the words after the colon. When it is the disk, make room and start the node again. |
| `command authority does not start`, `the fault events in the store cannot be opened`, or `the claims in the store cannot be opened for the API` | Read the words after the colon. [What to do with the store](#when-the-store-cannot-be-used) depends on them. |
| `the store does not take what the fault rule runs with` | The node stores the program and the binding of the rule before the rule runs. The words after the first colon say why it could not. If the disk is full, make room. If another connection keeps the store busy, the node has waited 5 seconds for it: close the program that has the store open. Then start the node again. With any other words the store itself is damaged or was changed, and starting again does not help: [put back a copy of the store](#put-back-a-copy-of-the-store). Without a copy, look at [what is still on the equipment](#release-the-values-before-you-give-the-node-a-new-path) before you give the node a new `path`. As at any stop, the node has released the values that it held, and `claims_left` counts those that are left. |
| `the disk did not answer in time` | The disk took more than 20 seconds for one step. Look for a program that keeps the store busy, or a disk that fails. |
| `the clock of the system did not answer in time` | The system took more than 20 seconds to say what time it is and whether that is right. Start the machine again. If that does not help, look for a fault of the machine or its system. |
| `the port of the API cannot be listened on` | Another program took the address while the node started. Stop it, or change `address` in `[api]`. |
| A cause that begins with `there is no thread`. Or there is no such line, and the log has `a panic` with `OS can't spawn worker thread`. | If the process is still there, end it first with Ctrl+C or `SIGTERM`. The system gives the node no more threads. Look at the free memory. Look also at the limit that the system or the service manager sets for the node, such as `TasksMax` of systemd. |
| `there are no threads` | The words after the colon say why. With `Too many open files`, raise the node's limit of open files in the system or the service manager, such as `LimitNOFILE` of systemd. |
| `the driver does not start`, `a point cannot be taken`, `a point cannot be collected`, or `the fault rule cannot be bound` | The check of the configuration file finds such a mistake before the start. So this is a defect of the node: report the line. |
| The name of a part and `ended`, such as `the API ended` | The part failed while the node started it. Start the node again. If the line comes back, report it. |

## What a refused start leaves on the equipment

The last run may have left values on the equipment. Most refused starts end before the node has read which ones, and
release nothing.

A start that is refused later releases them, as a stop does. The equipment then follows the next priority that has a
value on the device.

The cause does not always say which of the two it was. Look at the last line of the log:

| Last line | What the start did |
| --- | --- |
| `the node does not start`, or the end of a message that begins with `kelva-node:` | It released nothing. What the last run left stays there until a start gets through. |
| `the node has stopped before it read its ledger` | The same. |
| `the node has stopped, and not as it should` | It released the values that it could. `claims_left` [counts those that are left](/configure/run-and-stop-the-node/#what-is-left-after-a-stop). |
| `the node has stopped, and could not read its ledger at the end` | Nobody knows how many values are left. Start the node again when the cause is gone. |
| `told to stop a second time, so the node ends now; …`, or any other line | The node may have been releasing values when it ended. Nobody knows how many are left. Start the node again when the cause is gone. |

If the node ended with exit code 3, read
[When the node ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself) instead.

## When the store cannot be used

### Release the values before you give the node a new `path`

The old store may still have values that are on the equipment. Release them before you give the node a new `path`. A node
with a new store does not know of them.

Look at the last lines of the log from the last time that the node ran:

- `claims_left=0` means that, as far as the node knows, no command of its own is left on the equipment.
  [A value that the node does not count as its own](/configure/run-and-stop-the-node/#a-value-that-the-node-does-not-count-as-its-own)
  can still be there.
- With another number, look for the lines with `a claim`, such as `a claim is not released`. Each one names a point that
  may still hold a value of the node. Release it on the device yourself.
- Without a number, nobody knows. Look at every point in the `allow_list`.

Do not go by the exit code. It is 1 also when every value was released and the store could not record that.

| Words after the colon | What it means | How to release the values |
| --- | --- | --- |
| `has another shape than this node's` | Another version of the node made the store, or somebody changed the table that the line names. v0.2 and v0.3 each refuse a store of the other, and change nothing in it. | Run the version that made it with the old store, and stop it. From v0.2, follow [the steps to v0.3](#move-a-node-from-v02-to-v03). If that version refuses the store with the same words, no version can start with it. This is so when v0.1 was started on a store of v0.2.0. Move the store away with its `-wal` and `-shm` files and start the node with a new one: the line `a slot of the node holds a value without a claim` names each value that is still there on a point of the `allow_list` whose device answers. Look at every other point on its device. Release each value on the device yourself. If a person changed the table, do the same. |
| `the start counter of the node store has its highest number` | Somebody changed the store. No node can start with it any more. | Release them on the device yourself. |
| `the last entry of the node journal` | Somebody changed the store. No node can start with it any more. | Release them on the device yourself. |
| `database disk image is malformed` | The file is damaged, and no version can read it. | Release them on the device yourself. |

## Move a node from v0.2 to v0.3

v0.3 needs a new store. It converts nothing: the fault events, the journal, the site revisions and the record of commands
stay in the old one. Only v0.2 knows which values it has left on the equipment, so let v0.2 release them first.

**What this changes in the building:** the stop of v0.2 releases every value that it holds. After the start of v0.3,
command again what you still need.

1. Leave the program of v0.2, its configuration file and its store with the `-wal` and `-shm` files where they are. If you
   move the store away and v0.2 starts again after a crash, it begins with an empty one and releases nothing.
2. Copy the configuration file under another name, and keep the ids, the `allow_list` and the `level_table` as they are. In
   the copy, give `[store]` a new `path`. Name the time zone of the site as `time_zone` in `[site]` if it is not there.
3. Check the copy with v0.3 while v0.2 runs: `kelva-node --check <file>`. Go on when it accepts the file, and when the
   site that the first start would publish is what you expect.
4. [Stop v0.2](/configure/run-and-stop-the-node/#stop-the-node) and look for `claims_left=0` in its last line. With any
   other answer, or none, start v0.2 again with its own file, and stop it again when the device answers.
5. Look through the log of this last run of v0.2 for `a slot of the node holds a value without a claim`. `claims_left`
   does not count these values. Release each one on the device yourself.
6. Start v0.3 with the copy, and change the service to it. When every device has answered, look for the same line in its
   log.

If v0.2 is down already, after a crash or a loss of power, start it once more with its own file and store, and go on with
step 4. Do not start v0.3 first: with a new store it says `claims_left=0` also when a value of v0.2 is still on the
equipment.

To go back, take the same steps the other way round: stop v0.3, look for `claims_left=0`, and start v0.2 with its own file
and its old store.

## Put back a copy of the store

First see whether the store is at fault at all. If the line in the log has `Resource temporarily unavailable` or
`unable to open database file`, the store may be whole. The node may have too few threads or open files.

Look at the limits that the system or the service manager sets for it, such as `TasksMax` and `LimitNOFILE` of systemd.
Then start the node again. A copy does not help against a limit, and you lose what the store got since.

Use a copy that was made while the node was stopped. Files that were copied while it ran can be a damaged store
themselves, also with the `-wal` file. If a `-wal` file lies beside a copy of a stopped node, it belongs to the copy.

### What you lose with a copy of the store

**What you lose with a copy:** everything that the store got after the copy was made. That is each fault event, each
entry of the journal and each record of a command since then.

### Release the values, then put the copy in its place

**What this changes in the building:** the stop releases every value that the node holds. After the start, command again
what you still need.

1. Look for errors of the disk in the log of the operating system. If the disk fails, replace it first.
2. [Stop the node](/configure/run-and-stop-the-node/#stop-the-node) if it runs, and look at `claims_left` in its last
   lines. If it is not `0`, a value of the node may still be on the equipment. The copy may not know of it, and then no
   later stop releases it. Release it on the device before you go on.
   [What is left after a stop](/configure/run-and-stop-the-node/#what-is-left-after-a-stop) says what each answer means.
3. Move the store away, and keep it. It is the file that `path` in `[store]` names. If there are files beside it whose
   names end in `-wal` and `-shm`, they belong to it.
4. Put the copy in its place, under the same name. The user that runs the node must be able to write to it.
5. Start the node again, and see that the line `the node runs` comes and that the rule does not say
   [`parked`](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-is-parked).

After such a start, a new command to a point can be refused for some seconds with 409 `earlier_claim_open`. That happens
when the copy still has a value that was being changed. The [answer](/api/command-a-point/#if-a-command-is-refused) says
how long to wait.

### When there is no copy of the store

Without a copy, the rule runs again with an empty store. That one has no fault event, no journal and no record of a command
from before. Give the node a new `path`, after you have
[looked at what is still on the equipment](#release-the-values-before-you-give-the-node-a-new-path).
