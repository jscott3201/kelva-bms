---
title: See what the node uses
description: See how much the node writes and how much memory it takes, and when it restarts too often or its flash wears out.
sidebar:
  order: 9
---

The log says once an hour how much the node writes and how much memory it takes. This page says what the figures mean,
and when you have to do something.

The node measures how many bytes it writes, how long its parts keep the store to themselves, and how much memory it takes. It
also counts how often it has started within an hour and how late its fault rules run, and says how worn the flash is that holds
the store. The log has these lines when the node has started, once an hour, and at the end of a stop. All of them together take
less than 100 KB on a day without a restart. Each restart adds up to about 7 KB.

A node that [ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself) with exit code 3 writes
no last ones. Neither does one that is killed, or that gets a second signal while it stops.

| Line | What it tells |
| --- | --- |
| `bytes written` | `total` counts from the time in `since`, when the node started. `day` is the last 24 whole hours, without the hour that runs. `part` says whose bytes they are, as in the next table. |
| `how long the store was held` | `by` is a part of the node, as in [`a part of the node held the store for long`](/configure/read-the-log/). `changes` counts its changes since the start, and `longest_ms` is the time that the longest one kept the others out, in milliseconds. `over_50_ms` counts those that took longer than 50 ms. If that number grows fast, commands of people wait longer. |
| `the longest waits for the store` | The longest time since the start that a change has waited, in milliseconds: `command_ms` for a command of a person, and `other_ms` for all others. |
| `memory used` | About how many bytes of memory one `part` takes now, as in the table further down. |
| `memory of the process` | `total` is how much memory the whole process has in the machine, as Linux says. What Linux has moved to swap is not in it. |
| `memory that no part explains` | `not_accounted` is what is left of that `total` without the parts whose own number is `estimated`. |
| `starts within an hour` | `within_an_hour` counts the starts of the node in the hour that ended when this run began, this start included. The number stays the same until the next start. `across_reboots` says how many times the machine itself was started in between, without the times after which no node started. Above `0`, some of the starts can be [from before that hour](#when-the-node-starts-too-often). `at_least=true` means that there can be more: the node looks at 100 starts at most, or it could not read what was before them. |
| `too many starts within an hour` | The same, when they are three or more, also when you made all of them yourself. [See why the node restarts](#when-the-node-starts-too-often). It is a warning until this run is an hour old. |
| `how worn the flash was when the box started` | What an eMMC with the store says of itself: `life_a` and `life_b` are the shares of its estimated life that its two types of memory have used, and `pre_end_of_life` is about its spare blocks. **The figures are from the last start of the machine**, `hours_ago`, and [stay the same until the next one](#when-the-flash-wears-out). It is a warning when one of them could not be read, which then says `unknown not_read`. |
| `the flash was nearly worn out when the box started` | [Replace the device soon](#when-the-flash-wears-out). The warning comes each hour until the node stops, also when a figure cannot be read any more and says `unknown not_read`. If the disk does not answer any more, the line has the reason `no_answer` in place of the figures. |
| `nobody can say how worn the flash is` | `device` is the disk with the store, and `reason` says why it has no figures, as in the table further down. Without `device` nobody can tell which disk it is. |
| `how late the frames started` | A frame is one run of the fault rules of one `thread`, and it is due once in each period of a rule. `frames` counts those since the start of the node by how late they began, as a share of that period: `up to 5 %` are those over 1 % and up to 5 %, and `later` are those over 50 %. If the last numbers grow from hour to hour, the machine has too much to do. A frame that was lost is not here. It is in `a scan thread fell behind`, but frames that were lost while the machine was suspended are mostly in neither line. |
| `a part does not say what it uses` | The part did not answer within a second, or it is still busy with the question before, and `reason` is `no_answer`. If the line comes again an hour later, the part hangs. With `part="starts"` the disk is slow, and the number has a line of its own as soon as it is there. A stop right after the start gives that line too, and nothing is wrong then. With `part="starts"` and the reason `not_read`, nobody knows how often the node has started. The line `not every start in the journal could be read`, which came once before it, says why. |
| `not every start in the journal could be read` | `error` says why. It can be an error of the disk that does not come again, or damage to the store. The next start looks again. If the line comes then too, look for errors of the disk in the log of the operating system. |
| `the log has no last lines about what the node uses` | At the end of a stop nobody could read the numbers within 2 seconds. This run has no last ones. |

| `part` | What the bytes are |
| --- | --- |
| `log` | What the node has handed to standard error. The program that takes the lines decides how much of it gets to the disk. |
| `node_store_log` | What the stored changes have added to the log file of the store. It is `counted` until a change has more than about 1.6 MB, or is given up halfway. From then on it is `estimated` until the next start, because such a change can write more than it adds. A change that has not come back is in no number yet. |
| `node_store_checkpoint` | What the node has moved from that log file into the database of the store. |
| `snapshots` | What a stop stores of the fault rules, and a small record from each start. `part_of` says that `node_store_log` has these bytes too. It becomes `estimated` in the same way. |

A word behind each number says how good it is, in `found` or in the number itself:

| Word | What it means |
| --- | --- |
| `counted` | It is what happened. |
| `estimated` | The node worked it out from something else, and it can be too high or too low. |
| `at_most` | It cannot be more. It can be much less, because a page that has changed many times is written once. |
| `unknown` | The node does not know it, and says why. |

| Why it is `unknown` | What it means |
| --- | --- |
| `too_short` | The node has not run for 24 hours yet. |
| `not_read` | The node could not read what the number comes from. |
| `no_answer` | A part did not say how much memory it takes, so nobody knows what is left either. |
| `not_on_this_system` | The node reads the memory of the process and the wear of the flash only on Linux. |
| `not_supported` | The disk does not say how worn it is, or not in a way that the node knows. It knows that of an eMMC. An encrypted volume and one of a volume manager say nothing, also when they are on an eMMC. |
| `needs_privilege` | An NVMe drive says how worn it is, but Linux tells that only to an administrator. The node never runs as one. |
| `parts_say_more` | The estimates of the parts are higher together than the whole process. Either Linux has moved memory of the node to swap, which `total` leaves out, or one of the estimates is too high. If the machine uses no swap, please [report it](#report-the-memory-of-a-node). |

To see how much the node has written between two times, take the difference of `total` in two lines with the same `since`.
A restart begins again at zero.

## Memory

No number about memory is `counted`. Each part works its own out from what it holds:

| `part` | What the memory is for |
| --- | --- |
| `engines` | The programs of the fault rules and the engines that run them, worked out from the length of each program. A rule that keeps a long history of its inputs takes more than this says. |
| `point_table` | The points with their last values, and the commands that are not over. |
| `driver` | The points that the driver reads, and its record of the last requests to the devices. |
| `api` | The connections that are open with the answers that wait on them, and what the API has ready for its streams. Three things are not in it: an answer that the API is still working out, the body of a request that is still arriving, which has at most 64 KiB, and the older values of the points that it keeps for a stream whose program takes nothing. It can be 0 in the first lines, when the API has not begun yet. |
| `log_queue` | Lines of the log that nobody has taken yet, and the room for them. |

The store has no line. The node has up to nine connections to it, and each of them can keep about 2 MB of the database in
memory, so up to 18 MB in all. For a moment after a start it has one more. That memory is in `not_accounted`, and so are the
program itself and the stacks of its threads. So most of the memory of a small site is in that number.

Compare the hourly lines of one run with each other. The last lines of a stop come after the parts have ended, when many of
them hold nothing any more. After an orderly stop those of `engines` and `api` are always 0.

- **A part grows from hour to hour** although nobody adds points or rules. `driver` does so for many hours after a start,
  until it has its last 20,000 records, one for each request and one for each call that requests are made for, and then
  stays as it is. `api` does so while more programs are connected.
- **`not_accounted` grows and does not stop** while the parts stay as they are. Something that has no line takes the memory.

In both cases [report it](#report-the-memory-of-a-node).

## Report the memory of a node

[A report](https://github.com/jscott3201/kelva-bms/issues/new/choose) is public, so put only the lines about memory into it, and never
the whole log. These lines name no point and no person. The rest of the log names points, devices and network addresses, and
has the words that people gave as the reason of a command.

Each of the lines has `INFO memory` in it. If your log is in the file `kelva-node.log`, this prints only them:

```bash
grep 'INFO memory' kelva-node.log
```

Take those of a day or two, and read them before you send them.

## When the node starts too often

Each start costs the fault rules a part of what they have seen, and nobody commands anything until the node runs again. So a
node that restarts again and again can hide a fault.

1. Ask whether somebody restarted the node or the machine on purpose. Then nothing is wrong, and the warning is over when the
   node has run for an hour.
2. Otherwise look at the last lines of the log from the run before. They say whether somebody stopped the node, or whether it
   [ended itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself).
3. If the last lines say nothing of an end, look in the log of the operating system for a loss of power, a restart of the
   machine, or a program that killed the node.

**The warning can come too early. As long as the journal can be read, it never comes too late.** The node measures the hour with
a clock that begins again with each start of the machine, because the time of day can be wrong. That clock does not say how long
the machine was off, so the node counts that time as none. These cases have the warning although the starts were more than an
hour apart:

- The machine is switched on for a few minutes each time. After the third time the warning comes, however many days lie
  between.
- The power fails, and the last entry in the
  [journal](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop) is from soon after the start.
  The node knows of no later moment of that run. A run that you stop counts whole.
- The journal has lost or damaged the entry of a start. The start counts, although nothing says how long ago it was.

If `across_reboots` is `0`, all of the starts were within the hour, unless the journal is damaged.

The starts after you made a copy of the store are not in the copy. So after you
[put it back](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store), the node counts those from before
the copy.

## When the flash wears out

Flash takes only so many writes. Most eMMCs are soldered to the board, so a worn-out one means a new board. The node warns
when the device has used 80 % of its spare blocks (`warning`), hardly has any left (`urgent`), or has used `all` of its estimated
life. Nothing fails at that moment. But a device that is worn out takes no more writes, or loses some of what it has.

**What this changes in the building:** each stop releases every value that the node holds. Command again what you still need
after the start.

1. [Stop the node](/configure/run-and-stop-the-node/#stop-the-node), and copy the store and the files beside it to
   another machine. Then start the node again.
2. Plan to replace the board or the eMMC, or to move the store to another disk.
3. On that day, stop the node, make a **new** copy and leave the node stopped. What comes after a copy is not in it.
4. [Put that copy on the new disk](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store), and start the
   node there.

**Restart the machine to get new figures.** Linux reads them from the device only when the machine starts. A restart of the node
alone shows the same ones again. So on a machine that runs for a year the figures are a year old, and the warning can come only
after its next start.

An NVMe drive, an SSD, an SD card, an encrypted volume and one of a volume manager **never give a warning**, also when an eMMC is
below the volume. Ask an NVMe drive or an SSD with a tool of the operating system.
