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

4. Wait for the line `the node runs`. A line shortly before it, `the API listens`, has the address of the API in `api`.
5. [Read a point](/api/read-points-and-follow-the-stream/#read-a-point) to see that its values arrive.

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
  without. The node then [ends itself](#when-the-node-ends-itself), and if that hangs as well, systemd ends it. Its values
  stay on the equipment until the next start. An API or another service that fails does not end the signs.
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
[entry of its own](#what-the-store-keeps-of-each-start-and-stop) in the store.

To see before a restart what the start would publish,
[check the file](/configure/write-the-configuration-file/#see-what-a-start-would-change). The node can go on meanwhile.

To take a change back, [stop the node](#stop-the-node), put the old file in its place and start the node again. It publishes
the old site as a new revision. The revisions before stay in the store.

The time zone is the exception. If the old file does not name one, the site keeps the zone that came after it. Write the
former zone into `time_zone` in `[site]` as well. It was `Etc/UTC` if no file had named one before.

### When a fault rule first runs

A fault rule runs once in each of its periods, such as every 5 seconds or every 5 minutes. After a start its first run
can take up to one period. Until then the API says `no_frame_yet` for the rule, and nothing is wrong.

The node spreads the rules over the period, so that they do not all run in the same second. Each rule has a fixed place
in it for each piece of equipment. That place stays the same when you start the node again.

From its first run on the rule says `not_evaluated` while it warms up, unless it
[goes on after a short stop](#when-a-fault-rule-goes-on-after-a-short-stop). So `fault` or `clear` comes later still. The
reason is `loading` while the node builds what runs the rule. That is seldom longer than the first run. If `loading`
does not end, look in the log for lines with `part=loader`, and see [When a part fails](#when-a-part-fails).

If an input of the rule has had no usable value 5 minutes after the first run, the reason becomes `unable_to_start`. The
rule keeps trying.

### When a fault rule goes on after a short stop

A rule remembers how long something has lasted, such as a fan that does not start. After a short stop it goes on with
what it remembered, and does not warm up again. All of this must be true:

- You [stopped the node](#stop-the-node), and it ended in order. After a crash or a loss of power each rule starts fresh.
- The last run of the rule before the stop was on time and had a usable value for every input. Otherwise the node keeps
  nothing of the rule. If you stop the node twice in a row and the rule did not run in between, it starts fresh.
- The node is back before the next run of the rule is due. A rule that runs every 5 minutes gives you up to 5 minutes, and
  one that runs every 5 seconds seldom goes on.
- Every input of the rule has a usable value at that next run, and was not silent for longer than its
  `stale_after_seconds`.
- No time was lost. The machine was not paused, and nobody set its clock forward.
- The node knows how long it was away. If the machine started again in between, the node needs a
  [trusted clock](#keep-the-clock-right) before the stop and after the start. On systems other than Linux the node never
  knows it, and each rule starts fresh.
- The version of the engine, the program of the rule and the settings of its inputs are the same as before the stop. If you
  edit the configuration file, the rule starts fresh when one of its points has another object, another device or another
  `stale_after_seconds`, and when the equipment or the network has another `id`. A new address of the device or a new name
  of a point changes nothing here.

In every other case the rule starts fresh and warms up. After a start of the machine that can happen after a short stop
too, because each rule is then due at another time than before.

You see it in the [events of the rule](/api/read-points-and-follow-the-stream/#read-the-fault-events): those after the
start have `restored` in `run.began_because`. The first says `not_evaluated` with the reason `restarted`, because nobody
watched the time before it. The next run of the rule can say `fault` or `clear` again. When the rule started fresh
instead, `run.stored_state` in the same events [says why](/api/read-points-and-follow-the-stream/#see-what-a-rule-made-of-its-last-state).

### When a fault rule is parked

A rule with the reason `parked` finds no fault any more until you start the node again. The other rules go on. The log
has one line, `a fault rule is parked`, with the cause in `why`. The API has it in `because`:

| `because` | What happened |
| --- | --- |
| `panicked` | The rule failed twice within an hour. After the first time the log says `a fault rule has panicked`, and the rule goes on. |
| `engine_not_built` | The node cannot build what runs the rule. |
| `engine_build_stalled` | The `loader` hung or failed while it built what runs the rule. The node does not try that again. A rule that still runs goes on, and is parked when it next has to start fresh. That can be days later. |
| `clock_out_of_range` | The rule cannot work with the time that the node counts in, or time went back for it twice within an hour. After the first time the log says `a fault rule has found a step of the clock that nobody reported`, and the rule goes on. |
| `program_unreadable` | The store has a damaged record of the rule's program. The rule has not run since the node started, and starting the node again does not help. [Put back a copy of the store](#put-back-a-copy-of-the-store). |

For every reason but `program_unreadable`:

1. Find what the log says of the cause:
   - For `panicked`, read the hour before that line. It has the text of both failures.
   - For `clock_out_of_range`, look in the same hour for the line about a step of the clock.
   - For `engine_build_stalled`, search back for lines with `part=loader` and the `cause` `given_up` or `ended_unasked`,
     or with `after=parked`. They can be much older than the line of the rule.
2. Report it as a defect of the node, with those lines and the name of the rule.
3. [Stop the node](#stop-the-node) and start it again. The rule then starts fresh, and is parked again if the cause is
   still there.

### When the program of a rule cannot be read

The store keeps the program that each rule runs with, so that you can always find out what ran. If the disk or a person
has damaged that record, the node starts and parks the rule with `program_unreadable`. The log has the line
`what the store has of the fault rule's program cannot be read`, and `error` says what that is. The API answers, commands
work, and the node keeps the values that it holds. Only the rule finds no fault.

What helps is a copy of the store from before the damage.

### Put back a copy of the store

Use a copy that was made while the node was stopped. Files that were copied while it ran can be a damaged store
themselves, also with the `-wal` file. If a `-wal` file lies beside a copy of a stopped node, it belongs to the copy.

**What you lose with a copy:** everything that the store got after the copy was made. That is each fault event, each
entry of the journal and each record of a command since then.

**What this changes in the building:** the stop releases every value that the node holds. After the start, command again
what you still need.

1. Look for errors of the disk in the log of the operating system. If the disk fails, replace it first.
2. [Stop the node](#stop-the-node) if it runs, and look at `claims_left` in its last lines. If it is not `0`, a value of the
   node may still be on the equipment. The copy may not know of it, and then no later stop releases it. Release it on the
   device before you go on. [What is left after a stop](#what-is-left-after-a-stop) says what each answer means.
3. Move the store away, and keep it. It is the file that `path` in `[store]` names. If there are files beside it whose
   names end in `-wal` and `-shm`, they belong to it.
4. Put the copy in its place, under the same name. The user that runs the node must be able to write to it.
5. Start the node again, and see that the line `the node runs` comes and that the rule does not say `parked`.

After such a start, a new command to a point can be refused for some seconds with 409 `earlier_claim_open`. That happens
when the copy still has a value that was being changed. The [answer](/api/command-a-point/#if-a-command-is-refused) says
how long to wait.

Without a copy, the rule runs again with an empty store. That one has no fault event, no journal and no record of a command
from before. Give the node a new `path`, after you have
[looked at what is still on the equipment](#when-the-store-cannot-be-used).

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
That can happen after the line [`claims from before the machine started wait no longer`](#read-the-log).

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
rest was in order, and the log has a [line with `last state`](#read-the-log). It ends with 1 when the `state writer` itself
hung or failed during the stop, or when the thread that runs the rules hung.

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
| 3 | The node could not go on and ended itself at once. Its values are still on the equipment. [Start it again](#when-the-node-ends-itself). |

## Keep the clock right

The node never sets the clock of its machine. It asks Linux once a second whether a time service keeps the clock right,
and trusts the clock only if something speaks for it. No other system has that answer.

**What this changes in the building:** after a restart of the machine, a value stays until its time is over only if the
node trusts the clock. Without that the node [releases the value](#after-a-loss-of-power).

1. Run a time service on the machine, such as systemd-timesyncd or chrony.
2. If it is chrony, look for a line with `rtcsync` in its configuration file. If it is not there, add it and start chrony
   again. Without it Linux never says that the clock is right.
3. Start the node, and wait for the line `the clock is trusted` with `reason="synchronised"`. After a start of the
   machine that can take a few minutes. Each start of the node has a line that says how the clock stands.

Each line about the clock has a `reason`. The first three are trusted, and all others are not:

| `reason` | What it means | What to do |
| --- | --- | --- |
| `synchronised` | A time service keeps the clock right, and it is off by 5 seconds at most. | Nothing. |
| `kept` | It was synchronised at most 7 days ago, and nobody has set it since. | See why the time service does not reach its server. |
| `battery_backed_clock` | It was not synchronised since the machine started. The machine took the time from a clock chip that has kept it. | Nothing, if the site has no time server. |
| `cannot_say` | The system does not say whether its clock is synchronised. | Run the node on Linux. If it does run there, see that nothing keeps it from the system calls `adjtimex` and `clock_adjtime`, such as a filter of the service manager. |
| `error_too_large` | A time service keeps the clock right, and it can be off by more than 5 seconds. No clock chip speaks for it either. | See why the time service rarely reaches its server, or use a server that is nearer. |
| `not_synchronised` | The clock is not synchronised. Before, the system could not say so, or the clock could be off by more than 5 seconds. | Look at the time service. |
| `no_battery_backed_clock` | It was not synchronised since the machine started, and the machine has not taken the time from a clock chip. | Look at the time service. |
| `chip_unreadable` | The same, and the clock chip cannot be read. | Look at the time service, then at the chip. |
| `chip_differs` | The same, and the chip is more than 30 minutes from the clock of the system. It has most likely lost its power. | Put a new battery in, then set the clock. |
| `no_build_date` | The same, and this build of the node does not know its own date. It trusts no clock chip then. | Look at the time service. |
| `before_the_build_date` | The same, and the chip or the clock is earlier than the date of this build. | Set the clock. |
| `before_the_journal` | The same, and the chip or the clock is more than 30 minutes earlier than the last entry in the [journal](#what-the-store-keeps-of-each-start-and-stop) from before the machine started. | Set the clock. |
| `journal_unreadable` | The same, and an entry of the journal that the node needs to judge the chip cannot be read. | Look for errors of the disk, and at the time service. Without a time server, set the clock a minute off and then right again while the node runs, and restart the machine. |
| `stepped` | Somebody has set the clock by more than 2 seconds, and it was not synchronised after that. | Look at the time service. |
| `too_long_ago` | It was synchronised more than 7 days ago. | See why the time service does not reach its server. |

The node looks at the clock chip once after each start of the machine. To set the clock by hand, use
`timedatectl set-time`, which sets the chip too. It refuses while a time service is switched on, so switch that off with
`timedatectl set-ntp false` first. Then restart the machine: the node trusts the chip only after that. To start only the
node again changes nothing. `date -s` does not set the chip, so what you set is lost with the next start of the machine.

## After a loss of power

A value that the node wrote stays on the equipment when the node ends without a stop. The next start finds it in the
store and looks at the device first:

- After a restart of the machine, the value stays until the node [trusts the clock](#keep-the-clock-right), but for
  2 minutes at most. If the node trusts the clock then, and trusted it when it took the command, the value stays until
  its time is over. Otherwise the node releases it.
- If only the node ended, the value stays until its time is over or you stop the node.
- If somebody else wrote another value in the meantime, the node leaves that one alone.
- If the start is refused, for example because of a mistake in the configuration file, the node does none of this. The
  value stays until a start succeeds.

So a value whose time ran out while the machine was off can stay for up to 2 minutes after the node starts. You can
release it, or write a new one, without waiting. Until the node knows how much time a command has left, the API gives
`null` for it (`left_ms`).

If no time service answers within the 2 minutes, and no clock chip has kept the time, the node releases the value.

Systems other than Linux do not tell the two restarts apart. There the node releases the value in both cases.

## What the store keeps of each start and stop

The node store has a journal: a record of what happened, in the order in which it happened. The node never deletes or
changes an entry. The API shows the [fault events](/api/read-points-and-follow-the-stream/#read-the-fault-events) in it.
No page or API shows the other entries yet.

- **Each start** has the versions of the node and of its engine. It also says whether the run before it stopped, ended
  without notice, or that this is not known. Without notice means a loss of power, a kill, a second signal, an
  end with exit code 3, a disk that did not take the last record, or a start that the node gave up because it could not
  find out whether the disk had it.
- **Each stop** has its cause, each part that did not stop in time, and how many values may still be on the equipment.
- **A part of the node that hangs** has an entry when the node notices it, and one when the part goes on. A part that
  ends without being asked, is started again or is parked has one too. Each entry says how many entries before it the disk did not take. When the node
  [ends itself](#when-the-node-ends-itself) for a part, there may be no time for that entry. The log names the part.
- **A start that publishes a site revision** has two entries: one for the draft that it fills, and one for the revision
  that comes of it. A start with [the same site](#what-a-start-does-with-a-changed-file) has neither.
- **The configuration file changes who may command what**: the entry tells of another `allow_list`, another `level_table`
  or another `commands_per_minute` than at the start before. `node_file` is the SHA-256 digest of the file. `now` and
  `before` have a digest of the list, a digest of the table with who confirmed it and when, and the number. A comment,
  another order of the points and a default that you write out change none of them. The entry does not have the points
  themselves or the name of a person, so keep the older files. The first start with a store has such an entry too, with
  nothing before. If the entry before cannot be read, `previous_unreadable` is `true` and the entry has nothing before.
- **What a fault rule runs with** has an entry when the store gets it: one for its program, and one for its binding,
  which says what point feeds each input. A start with the same rule and the same points adds none. The entry of a binding
  also says whether the one before could not be read.
- **The time zone data has changed**: the entry has the copy and the release that the node uses now, why it is that copy,
  and the copy and the release before. It also has the time zone of the site. The first start with a store has such an
  entry too, with nothing before. A start with the same copy and release adds none, also when the site has another zone.
  If the entry before cannot be read, `previous_unreadable` is `true` and the entry has nothing before.
- **A scan thread that lost frames** has an entry when it has caught up, or when it has been behind for a minute and
  again when it has caught up then. A scan thread runs the fault rules, and it loses a frame when it is too busy. The entry
  has the lost frames, the longest delay, and how long before the entry the first loss was seen. Each thread has at most one
  entry a minute. What comes sooner goes into the next entry, and so does what the disk did not take. What has no entry
  when the node stops is in the last lines of the log. After a kill, or an end with exit code 3, the journal misses what the
  thread lost after its last entry: up to a minute of it, or more if that entry says that the thread was still behind.
- **A fault rule that says something else than before** has an entry, the fault event. It also has two things that the API
  does not show: the time at which the node found the change, and whether the disk took the entry late.
- **When a fault rule last gave an answer** has an entry at a planned stop, `faults.rule.stopped`. The entry is no fault
  event, so the API does not show it. It has the time of the last `fault` or `clear`, and since when the rule has said
  neither. It also counts what happened since the last fault event: the runs that the engine refused, and the runs and
  events that nobody took down. After the next start, the rule has that time in `last_evaluated_at` until it says `fault` or
  `clear` again. After a loss of power or a kill there is no such entry. Then `last_evaluated_at` is what the last fault
  event says, and the rule can have been `clear` for months after that. A planned stop can leave no entry either, for
  example when the disk is busy. In most cases the [log](#read-the-log) then says why. It has no line about it when the event
  recorder was [parked](#when-a-part-fails), was waiting for its next start, or did not end in the time that the stop gives
  it.
- **The clock was set** by more than 2 seconds: the entry has the direction, how far, and why as far as the node can tell.
  The reason is `first_synchronisation` after a start of the machine, `while_the_node_was_down`, or `clock_set` for every
  other.
- **The trust in the clock has changed**: the entry has the state before and after, each with its
  [reason](#keep-the-clock-right), and when the clock was synchronised last. The first look at the clock after each start
  of the machine has an entry too. So has the last look of a stop, when the clock is synchronised or the journal misses a
  change. The next start goes on from there.
- **Another version of the engine stored the last states of the fault rules**: the first start after such a change has an
  entry with that version and the number of states. Nobody can use them.

The clock has at most one entry a minute of each of the two, but for that one at the stop. The next one has how many
changes were held back, and for a clock that was set the sum of them. It also says how many entries the disk did not take.

A part that keeps changing has at most one entry a minute. It has the state that holds then, and how many changes were
held back. An end without being asked and a park have their entry at once, but for the API: from its fourth failure in an
hour on it has one entry an hour, until an hour has passed without one. If the disk does not take an entry, the node writes
another one a minute later, with the state that holds then, until the disk has it. The log has every change, and it
alone has the start and the ordinary stop of a part.

When the disk hangs again and again, the node replaces the `state writer` or the event recorder each time, and does not park
it for that. From the fourth time in an hour on, such a part has one entry an hour, with the state that holds then and the
number of changes that were held back. When an hour has passed without another one, it has one a minute again. A failure that
[counts for parking](#when-a-part-fails) never waits for that hour: it has its entry at once when the disk has held the part
up in the last hour.

A start whose entry cannot be stored does not run.

This version does not check its store by itself. It finds damage when it reads the damaged place, which can be long after
the damage was done.

Some damage it never finds. After a crash or a loss of power, damage in the `-wal` file can take away the newest changes
without any message. So keep [copies of the store](#put-back-a-copy-of-the-store) that were made while the node was
stopped, and more than the newest one.

A stop also stores the last state of each fault rule, such as how long a delay has run. It replaces what the stop before
it stored. The node looks at its clock right before that, and stores no state when it finds that time was lost, for example
because the machine was paused. Only the next start can use these states, and only
[after a short stop](#when-a-fault-rule-goes-on-after-a-short-stop).

If you put the store back from a copy, the next start says how the last run looked in the copy. If the node ran while
the copy was made, that is "without notice", although the run went on.

## Read the log

The log goes to standard error, with one line for each event. Times are in UTC. It has a line for each change that the
node makes to the equipment, and for each change of its own state. It has none for a value that the node reads.

A line that begins with `WARN` or `ERROR` after the time is one that a person should look at. All others have `INFO`.

What the node watches, such as a device, has a line at the start and one each time that its state changes. So does each
part of the node itself.

| Line | What it tells |
| --- | --- |
| `this system does not name its boots, so a node that runs releases the claims from before its start` | The system is not Linux, or the node may not read `/proc/sys/kernel/random/boot_id`. So the node cannot tell whether the machine has started again, and once it runs it [releases what an earlier start has left](#after-a-loss-of-power). Nothing is released yet when the line comes, and a start that is refused releases nothing. |
| `this start has its number` | `start` counts the starts of the node with this store. It is higher at each start, also after the clock was set back. A store that you restore from a copy goes on from the number of the copy. |
| `the node file has changed the site` | The configuration file says something else than the site revision before. The node has [published a new one](#what-a-start-does-with-a-changed-file) and runs by it. `revision` is its number, and `change` says what has changed. There is one line for each thing, and after 100 of them one line counts the rest. The first start with a store has one line for the whole site. If a name or a reason has changed, the line says only that. |
| `this site revision is in force` | The node runs by the site revision with the number `revision`. With `published_by="the node file"`, `file` is the SHA-256 digest of the configuration file that has published it. On Linux `sha256sum node.toml` prints that of a file, so you can find the right one among older files. It need not be the file of this start: that one can say the same of the site in other words. |
| `this site revision is in force, and nobody can say who has published it` | The record of who has published the revision is damaged, or somebody has changed it. The site itself is as it was published, and the node runs by it. Do not put back a copy of the store. If nobody has changed the store by hand, look for errors of the disk in the log of the operating system. |
| `the site keeps its time zone, and the one of the node file is not used` | The two differ, and the node does not know that an earlier configuration file has set `of_the_site`. The node runs, and goes by that one. If it is right, take `time_zone` out of the file. If it is wrong, `why` says [what you can do](#when-the-site-keeps-its-time-zone). |
| `open drafts of the node file are not as the node has stored them` | A start fills a draft before it publishes a site revision. Earlier starts have left some that were changed after that, and `drafts` counts them. The node uses nothing of them, and the line comes back at every start. You need not do anything about the drafts, and do not put back a copy of the store. If nobody has changed the store by hand, look for errors of the disk in the log of the operating system. |
| `the store gets the node file of this start as the one that has decided what feeds the fault rule` | The store has a new record of which point feeds each input of the rule, and it names the configuration file that has decided it. `why` says why that is the file of this start and not the one that was first to say it. Both say the same, so nothing is wrong with the rule and you need not do anything. |
| `the site has its time zone` | `zone` is the [time zone](/configure/write-the-configuration-file/#site) of the site. `source` says where its rules come from: `system` is the operating system, and `bundled` is the copy that is a part of the node. `release` is the version of the rules, and `reason` says [why it is that copy](#why-the-node-uses-that-time-zone-data). |
| `the site has its time zone, and the zone data of the operating system cannot be used for it` | The node uses its own copy of the rules, and `reason` says why. With `file_missing`, the operating system has newer rules but no file for this zone. Some systems have the old names in a package of their own: on Debian and Ubuntu, install `tzdata-legacy`, or use the new name of the zone. With `file_too_large`, `file_does_not_parse` or `unreadable`, install the time zone data of the operating system again. Restart the node after that. |
| `the journal cannot say which zone data the node used before` | The [record](#what-the-store-keeps-of-each-start-and-stop) of the zone data is damaged, or another version of the node wrote it, and `error` says which. The start stores a new one. If the disk does not take that either, the [node does not start](#when-the-node-does-not-start). If the record is damaged, look for errors of the disk. |
| `the journal cannot say which allow list, level table and commands per minute the node went by before` | The [record](#what-the-store-keeps-of-each-start-and-stop) of these three is damaged, or another version of the node wrote it, and `error` says which. The start stores a new one, and goes by the file as always. If the disk does not take the record either, the [node does not start](#when-the-node-does-not-start). If it is damaged, look for errors of the disk. |
| `the API listens` | `api` is the address of the API. The API answers from this line on. |
| `the API takes connections again` | The API failed, and another one answers now at `address`. `bound_anew=true` means that the port itself had failed and the node has opened it again. |
| `the API cannot go on` | The API ends, and `error` says why. The node [starts another one](#when-a-part-fails). |
| `a request keeps a worker of the runtime past its deadline` | A request to the API has hung for more than a minute, and nothing can end it. `operation` names what was asked for. The API goes on, but it has one thread less for its work. It is a defect of the node: report the line. If there are more of them, [stop the node](#stop-the-node) and start it again. When no thread is left, [the API answers nobody](#when-the-api-no-longer-answers). |
| `a request that kept a worker of the runtime has ended, and the worker is free again` | The request came to its end after all. |
| `network` | Whether the BACnet/IP port is open: `starting`, `up`, `degraded` or `down`. |
| `device` | Whether the device answers: `not asked`, `online`, `offline`, or `replaced` by another device. `points_down` counts the points without a usable answer. |
| `a fault event is stored` | A fault rule has a new answer, and the store has it. `event` is the number of its entry in the [journal](#what-the-store-keeps-of-each-start-and-stop), `rule` and `equipment` say what it is about, and `answer` is what the rule says, such as `fault` or `clear`. |
| `a fault event cannot be stored and is given up` | The event is longer than an entry of the journal may be. It is lost, and `answer` is what the rule said. The events after it are stored, and the next one says that one is missing. The check of the configuration file refuses a rule that can have such an event, so this line is a defect of the node. Report it. |
| `the journal may not say when the fault rule last gave an answer before this stop` | The stop goes on, and the values on the equipment are not affected. `cause` says why the [entry](#what-the-store-keeps-of-each-start-and-stop) is missing, or why nobody knows whether it is there. Most often the rule did not run since the event recorder started, or the disk was busy. Without the entry, `last_evaluated_at` is what the last fault event says after the next start, and it can be older than the truth. |
| `fault rule` | Whether the rule runs and its events are stored. `frames="none yet"` means that its [first run](#when-a-fault-rule-first-runs) is still to come. `storage="fails"` means that the store does not take the events now. They wait, and `error` says why. It stays so until one of them is stored. When the disk is slow, the node waits up to a minute before it tries again. `storage="ended"` means that nobody stores the events: the event recorder is being replaced, or it is [parked](#when-a-part-fails). `storage="file is gone"` means that the store was moved or deleted. Put it back. When the event recorder has to be started again before that, it is soon parked. Then start the node again once the file is back. |
| `the store does not have every fault event` | The node stopped, and some fault events are not in the store. `unstored` counts the events, and `frames_lost` how often a rule ran and nobody took down what it said. An event also stays out when the node stops while the event recorder is down. |
| `nobody knows whether the store has every fault event` | The node stopped and could not count them in time. Some may be missing. |
| `the store has a new binding of the fault rule` | This is the first start with the store, or somebody changed the inputs of the rule in the configuration file. `binding` is the id of the new record. |
| `the newest binding in the store cannot be read` | The record of what point feeds each input of the rule is damaged, and `error` says what cannot be read. The node has saved a new one from the configuration file, `saved_instead` is its id, and the rule runs. Look for errors of the disk. Without `saved_instead` nothing was saved. Then the program is damaged too, as the next line of this table says, or the [node does not start](#when-the-node-does-not-start). |
| `what the store has of the fault rule's program cannot be read` | The rule is parked, and `error` says what is damaged. [Put back a copy of the store](#put-back-a-copy-of-the-store). |
| `a scan thread fell behind` | The thread that runs the fault rules was so busy that a rule lost frames: the next one was due before the last had its turn. They are not made up for. `thread` is the name of the thread, `frames` counts the lost frames, and `longest_delay_s` is the longest time in seconds that a rule had to wait. `run="ended"` means that the thread has caught up. `run="goes_on"` means that it has been behind for a minute. There is a second line when it catches up, with the frames that it lost since the first one. `run="stopped"` means that the node stopped before it had. If the line comes again and again, the machine is too busy. |
| `the clock is trusted` | [`reason`](#keep-the-clock-right) says why, and `before` has the reason until then. |
| `the clock is not trusted yet` | The machine has started less than 2 minutes ago as far as the node knows, and the time service may still need a while. `wait` is `waiting` for as long. |
| `the clock is not trusted` | [`reason`](#keep-the-clock-right) says why, and what to do. `wait` is `untrusted_after_the_wait` when no trusted clock came within the 2 minutes, and `trusted` when one did. |
| `the clock was stepped` | Somebody or something has set the clock, `amount_ms` milliseconds `forward` or `back`. With the `reason` `first_synchronisation` it was the time service after a start of the machine, and nothing is wrong. |
| `the system cannot say whether its clock is synchronised` | `error` says why. The node trusts no clock then. There is one such line in each run of the node. |
| `ledger` | `open` counts the values that the node holds, and `orphans` those at its priorities that it does not count as its own. `not_read` counts the points whose priorities it had not read when the line was written. No new line comes when it has read them, so `orphans=0` says nothing about these points. |
| `a slot of the node holds a value without a claim` | The point that `point` names holds a value that the node does not count as its own. `level` is the command level and `slot` the priority on the device. The node never releases it: [release it yourself](#a-value-that-the-node-does-not-count-as-its-own) if nobody needs it. |
| `claims from before the machine started wait until its clock is known` | The machine has started again, and the node does not trust its clock yet. `claims` counts the points whose value [stays until then](#after-a-loss-of-power). |
| `claims from before the machine started wait no longer, because the wait for the clock does not end` | After `waited_s` seconds the node still did not know whether its clock is right. It releases each value that still waited. If the line `a look at the parts came late` is right before or after it, the process had stood still for minutes, such as in a paused container. Nothing is wrong with the node then. Otherwise it is a defect of the node: report the line, [stop the node](#stop-the-node) and start it again. That stop may not end. If the node still runs after 5 minutes, send the signal a second time, which ends it at once. The values that are left then stay on the equipment until the next start, so start the node again right away. |
| `the ledger cannot store` | The disk is full or the store is gone. The node takes no new command, and releases work all the same. If `error` says that another connection keeps the store busy, the disk is well: the node tries each new command. Another program may be writing to the store, or the node itself has a long change under way. If `error` names a table, somebody changed it while the node ran. Stop the node, and look at [what is still on the equipment](#when-the-store-cannot-be-used) before you give it a new `path`. |
| `the store cannot move its log into the database` | The store puts every change into a log file beside it first, and moves it into the database later. The disk did not take that step. No change is lost, and the node tries again after its next change. Until then the log file grows, so look at the disk and the room on it. If `error` ends with `the thread of the checkpoint failed`, the node does not try again before its next start: restart it. |
| `the store takes long to move its log into the database` | That step has taken more than a minute. The node goes on meanwhile. A disk that slow may be about to fail. |
| `the store moves its log into the database again` | The step worked again, in `last_s` seconds. |
| `a part of the node held the store for long` | One change kept the store for more than two seconds, and others had to wait. `by` is the part of the node whose change it was: `points` for commands and releases, `faults` for fault events, `runtime` for the program and the binding of a fault rule and for the last states of the fault rules, `model` for the site revisions, `base` for the [journal](#what-the-store-keeps-of-each-start-and-stop), and `node` for the start of the node, when it makes its tables. `held_s` is for how many seconds it had the store when the line was written. It may have gone on after that. If the line comes again and again, the disk is too slow. |
| `a program outside of the node held the store for long` | The node waited `held_s` seconds until it could write to the store. Most often another program has the store open, such as a tool for databases. Close it. If there is no such program, the disk was slow to answer: look for errors of the disk in the log of the operating system, and for other programs that write much to the same disk. |
| `the store is busy, so the fault events wait until it is free` | Another program had the store when the node started. The node stores the fault events later. If the program keeps the store for more than 5 seconds, the [node does not start](#when-the-node-does-not-start). |
| `another version of the engine stored the last states of the fault rules, so nobody can use them` | The version of the node has changed since the last stop. `snapshots` counts the states, and `engine_version` is the version that stored them. Nothing is wrong: the rules start fresh and [warm up](#when-a-fault-rule-first-runs). |
| `the journal does not say whether the last states of the fault rules can be used` | The node could not read these states, or the disk did not take the record of them. `cause` says why. The node goes on. |
| `the last state of a fault rule cannot be read, so the rule starts fresh` | The store does not give what the last stop stored of the rule that `rule` names, and `cause` says why. The rule [warms up](#when-a-fault-rule-first-runs) as after a long stop. If `cause` says that the disk image is malformed, the store is damaged: [put back a copy of the store](#put-back-a-copy-of-the-store). |
| `a fault rule does not go on from its stored state` | The engine did not take what the last stop stored of the rule that `rule` names, or the rule failed before it had run once with it. `why` gives the reason. The rule starts fresh and [warms up](#when-a-fault-rule-first-runs). Its events have `refused_by_engine` in [`run.stored_state`](/api/read-points-and-follow-the-stream/#see-what-a-rule-made-of-its-last-state). The next stop stores a new state. If the line comes again after that, report it. |
| `the store does not have the last state of every fault rule` | The stop could not store these states. `rules` counts the rules whose state is missing, and `cause` says why. Most often the disk did not take them, or not in time. With `no state writer came to it` the [`state writer`](#when-a-part-fails) was `parked`, waited for its next start, or hung before it took them. The stop goes on, and nothing on the equipment depends on it. |
| `nobody knows whether the store has the last state of every fault rule` | The `state writer` took these states, and did not say in time what came of them, or the disk did not say it. The store may have them, or may still get them. `rules` counts the rules that this is about, and `cause` says why. The stop goes on, and the next start finds what is there. |
| `the states of the fault rules from earlier starts were not all deleted` | A stop deletes these states, because nobody can use them. The disk did not take that, or there was no time left for it, and `cause` says why. Nothing is lost, and the next stop deletes them. |
| `the state of a fault rule was not captured for the next start` | The node could not take the last state of the rule that `rule` names, and `why` says the reason. It is a defect of the node: report the line. |
| `nobody could look at the clock after the last frames of a scan thread, so its fault rules start fresh the next time` | The look at the clock before the last states of the fault rules are stored has failed. So nobody knows whether time was lost, and `rules` counts the rules whose state is not stored. The stop goes on. It is a defect of the node: report the line. |
| `a look at the clock hangs or has panicked` | It is the same look at the clock. The [journal](#what-the-store-keeps-of-each-start-and-stop) may miss the last change of the clock before the stop. The stop goes on. The next start finds a step that has no entry, unless the machine was started again in between. When the look hangs, the line above does not come, but the fault rules that wait for it start fresh the next time all the same. |
| `a part has changed` | `part` names a part of the node, such as `driver` or `API`. Its state was `before` and is `after`, and [`cause`](#when-a-part-fails) says why. |
| `a part is parked and stays down` | The `loader`, the `state writer` or the event recorder failed too often, or two of its threads hang, or the changes of the event recorder held the store for too long twice. The node goes on without it. [Start the node again](#when-a-part-fails) to have it back. |
| `a part was not started` | The next start of the API, the `loader`, the `state writer` or the event recorder failed, and `cause` says why. It counts as a failure of the part. |
| `a part fails more often than a service may, and is started again all the same` | The API has failed a fourth time in 10 minutes. The node goes on starting it, and [you can look for the reason](#when-a-part-fails). The line comes once, and again only when the API was well for 10 minutes in between. |
| `the store holds up the start of a part, and no other start begins before it is free` | `part` is the API, the event recorder or the `state writer`. It is being started again, and has waited 30 seconds for the disk. The node goes on waiting. Without the event recorder no fault event is stored until then. |
| `a task that was given up does not end, and keeps a worker of the runtime` | The API hung and was given up, and it still holds a thread of the node. Its connections have ended, but a client that connected in the moment when it hung may still wait: let it connect again. The node [starts another API](#when-a-part-fails). As for a request that hangs, the API has one thread less for its work: report the line, and start the node again if there are more of them. |
| `a task that was given up has ended, and its worker of the runtime is free again` | The old API came to its end after all. It has begun no write since it was given up. |
| `the runtime of the services does nothing any more, so the API answers nobody` | Every thread that the API could run on has hung for `silent_s` seconds. The node goes on with its automation, and [a restart brings the API back](#when-the-api-no-longer-answers). The line comes once. |
| `the runtime of the services goes on, and the API can answer again` | One of these threads is free again. |
| `the runtime of the services does everything late` | The API had too much to do for `late_s` seconds in a row. It may still answer, but slowly. If it ends meanwhile, the node starts no other one before this is over. The line comes once, and again only when the API was in time in between. Send it fewer requests at a time. If nobody sends many, report the line. |
| `a part ended without being asked` | A part failed: `cause` says why, and `before` is the state that the part had. When the line goes on with `and the node cannot go on without it`, the node [ends itself](#when-the-node-ends-itself). When it goes on with `and the node stops`, the node stops with exit code 1: look at [`claims_left`](#what-is-left-after-a-stop), as after every stop. |
| `the node cannot go on without a part that failed` | The node [ends itself](#when-the-node-ends-itself) with 3. `part` names the part, and `cause` says whether it was `silent` or `ended_unasked`. With `part=core_runtime`, or with `also_silent="core_runtime"` beside another part, not only one part hung: nothing went on any more that reads the equipment and commands it. `core_runtime_answers=false` says the same of the last second, and `service_runtime_answers=false` says it of the API. `core_runtime_late_ms` and `service_runtime_late_ms` are how many milliseconds late each of the two was with what it does once a second. |
| `the stop does not come to its end` | A stop took longer than `limit_s` seconds. The node ends itself with 3. `part` is the part that was being stopped. The other fields say the same as in the line `the node cannot go on without a part that failed`, one row up. |
| `nobody watches the parts of the node any more` | What looks for parts that hang has failed. The node [ends itself](#when-the-node-ends-itself) with 3. |
| `the task that runs the node failed` | What starts and stops the parts has failed. The node [ends itself](#when-the-node-ends-itself) with 3. |
| `the ledger of the claims cannot be read` | Command authority hung during the stop. Nobody knows how many values are left, and `claims_left` is `"not known"`. |
| `a look at the parts came late` | The machine slept, or it was too busy for the node. The look came `late_ms` milliseconds late. No part counts as hanging for that. |
| `the journal misses a change of a part` | The disk did not take the [record](#what-the-store-keeps-of-each-start-and-stop) that a part hangs, goes on or has ended. The node tries again each minute, with the state that the part has then. There is no further line until the disk takes one. |
| `the journal has the state of a part again` | The disk took a record of this part after it had refused `refused` of them. `after` is the state that the record has, and `held_back` counts the changes that waited for it. The change to that state does not count when the node wrote its first record at once, as it does for the end of a part. |
| `too many changes wait, and the journal misses this one` | The disk has not answered for some time, and eight records of this part wait for it, or there is no more room for any. The next record that the disk takes counts the changes without one. |
| `nobody stores the changes any more, and the journal misses this one` | The part of the node that writes these records has failed. The journal has none until the next start, also when an earlier line says that the node tries again. Each part has this line once. |
| `the journal misses the overruns of a scan thread` | The journal has no [record](#what-the-store-keeps-of-each-start-and-stop) of `frames` that a scan thread lost in `runs` times that it fell behind, and `error` says why. The node tries again each minute, and the next record has these frames too. There is no further line until the journal has one. If `error` is `nobody stores the entries any more`, the part of the node that writes these records has failed. The journal has none then until the next start. |
| `the journal has the overruns of a scan thread again` | The disk took a record of this thread after it had refused `refused` of them. `frames` counts all that the record has. |
| `the journal misses an entry of the clock` | The disk did not take a [record](#what-the-store-keeps-of-each-start-and-stop) of the clock, and `error` says why. `of` says which: `the steps of the clock` or `the trust in the clock`. The next record has it too. For the trust the node tries again each minute, and for a step not before the next one. |
| `the journal has an entry of the clock again` | The disk took such a record after it had refused `refused` of them. |
| `the journal cannot say how the clock stood before` | The node could not read what the journal has of the clock, and `error` says why. An entry that another version of the node wrote is one reason. It then trusts the clock only once it is synchronised. |
| `the journal misses the last entries of the parts` | The node stops, and `missing` counts the records that the disk did not take in time and that no later record tells of. |
| `the last changes of a part have no entry in the journal` | The node stopped before the disk had a record of them: within a minute of the last one, within an hour for an API that [keeps failing](#what-the-store-keeps-of-each-start-and-stop) or a part that the disk holds up again and again, or because the disk did not take it. `count` says how many they are. The lines before have them. |
| `the last overruns of a scan thread have no entry in the journal` | The node stopped before the journal had a record of the last `frames` that a scan thread lost: within a minute of the last record, because the disk did not take it, or because the thread did not stop in time. `runs` counts the times that it fell behind, without one that it never told of. If the node could not find out whether the disk had the last record, `frames` has those of that record too. |
| `the last steps of the clock have no entry in the journal`, `the last changes of the trust in the clock have no entry in the journal` | The node stopped before the disk had a record of them: within a minute of the last one, or because the disk did not take it. `count` says how many they are. The lines before have them. |
| `the journal may not have the entry of this stop` | The disk did not take the last record of this run. Without it the next start records that this run ended without notice, as after a loss of power, or that its end is not known. The values on the equipment are not affected. |
| `it did not stop in time, and is given up part=journal` | The disk did not answer for 12 seconds when the node wrote the last record of this run. The next start then records the same as in the line above. The values on the equipment are not affected. |

The state of a device or of the network can change many times in a second. It has at most one line in a second then.
`held_back` counts the changes since the line before that have none of their own.

If nobody takes the lines, the node goes on without them. It never waits for its log. When somebody takes them again, a
line says how many are lost.

### See what the node uses

The node measures how many bytes it writes, how long its parts keep the store to themselves, and how much memory it takes. It
also counts how often it has started within an hour and how late its fault rules run, and says how worn the flash is that holds
the store. The log has these lines when the node has started, once an hour, and at the end of a stop. All of them together take
less than 100 KB on a day without a restart. Each restart adds up to about 7 KB.

A node that [ends itself](#when-the-node-ends-itself) with exit code 3 writes no last ones. Neither does one that is
killed, or that gets a second signal while it stops.

| Line | What it tells |
| --- | --- |
| `bytes written` | `total` counts from the time in `since`, when the node started. `day` is the last 24 whole hours, without the hour that runs. `part` says whose bytes they are, as in the next table. |
| `how long the store was held` | `by` is a part of the node, as in `a part of the node held the store for long`. `changes` counts its changes since the start, and `longest_ms` is the time that the longest one kept the others out, in milliseconds. `over_50_ms` counts those that took longer than 50 ms. If that number grows fast, commands of people wait longer. |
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

#### Memory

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
  until it has its last 10,000 requests, and then stays as it is. `api` does so while more programs are connected.
- **`not_accounted` grows and does not stop** while the parts stay as they are. Something that has no line takes the memory.

In both cases [report it](#report-the-memory-of-a-node).

#### Report the memory of a node

[A report](https://github.com/jscott3201/kelva-bms/issues/new/choose) is public, so put only the lines about memory into it, and never
the whole log. These lines name no point and no person. The rest of the log names points, devices and network addresses, and
has the words that people gave as the reason of a command.

Each of the lines has `INFO memory` in it. If your log is in the file `kelva-node.log`, this prints only them:

```bash
grep 'INFO memory' kelva-node.log
```

Take those of a day or two, and read them before you send them.

#### When the node starts too often

Each start costs the fault rules a part of what they have seen, and nobody commands anything until the node runs again. So a
node that restarts again and again can hide a fault.

1. Ask whether somebody restarted the node or the machine on purpose. Then nothing is wrong, and the warning is over when the
   node has run for an hour.
2. Otherwise look at the last lines of the log from the run before. They say whether somebody stopped the node, or whether it
   [ended itself](#when-the-node-ends-itself).
3. If the last lines say nothing of an end, look in the log of the operating system for a loss of power, a restart of the
   machine, or a program that killed the node.

**The warning can come too early. As long as the journal can be read, it never comes too late.** The node measures the hour with
a clock that begins again with each start of the machine, because the time of day can be wrong. That clock does not say how long
the machine was off, so the node counts that time as none. These cases have the warning although the starts were more than an
hour apart:

- The machine is switched on for a few minutes each time. After the third time the warning comes, however many days lie
  between.
- The power fails, and the last entry in the [journal](#what-the-store-keeps-of-each-start-and-stop) is from soon after the
  start. The node knows of no later moment of that run. A run that you stop counts whole.
- The journal has lost or damaged the entry of a start. The start counts, although nothing says how long ago it was.

If `across_reboots` is `0`, all of the starts were within the hour, unless the journal is damaged.

The starts after you made a copy of the store are not in the copy. So after you
[put it back](#put-back-a-copy-of-the-store), the node counts those from before the copy.

#### When the flash wears out

Flash takes only so many writes. Most eMMCs are soldered to the board, so a worn-out one means a new board. The node warns
when the device has used 80 % of its spare blocks (`warning`), hardly has any left (`urgent`), or has used `all` of its estimated
life. Nothing fails at that moment. But a device that is worn out takes no more writes, or loses some of what it has.

**What this changes in the building:** each stop releases every value that the node holds. Command again what you still need
after the start.

1. [Stop the node](#stop-the-node), and copy the store and the files beside it to another machine. Then start the node again.
2. Plan to replace the board or the eMMC, or to move the store to another disk.
3. On that day, stop the node, make a **new** copy and leave the node stopped. What comes after a copy is not in it.
4. [Put that copy on the new disk](#put-back-a-copy-of-the-store), and start the node there.

**Restart the machine to get new figures.** Linux reads them from the device only when the machine starts. A restart of the node
alone shows the same ones again. So on a machine that runs for a year the figures are a year old, and the warning can come only
after its next start.

An NVMe drive, an SSD, an SD card, an encrypted volume and one of a volume manager **never give a warning**, also when an eMMC is
below the volume. Ask an NVMe drive or an SSD with a tool of the operating system.

### Why the node uses that time zone data

`the site has its time zone` has one of these reasons. None of them is an error.

| `reason` | What it means |
| --- | --- |
| `system_is_newer` | The copy of the operating system is newer, and the node uses it. |
| `same_release` | Both copies are the same release. The node uses its own. |
| `system_is_older` | The copy of the operating system is older. The node uses its own. |
| `no_release_declared` | The copy of the operating system does not say its release, so it counts as older. The node uses its own, also after an update of the other. |
| `no_system_files` | The operating system has no time zone files. The node uses its own copy. |

### When the site keeps its time zone

The node replaces the time zone of the site only when it knows that a configuration file has set it. Somebody else may have
corrected it, and an old file must not undo that. The end of `why` in the line `the site keeps its time zone, and the one of
the node file is not used` tells you which case it is:

- `The next start asks again`: this start got no answer in time. Close every other program that has the store open, and start
  the node again.
- `what the store has of that change was altered, or it was too many changes ago`: no start will ever find out who has set
  it. The site keeps this time zone, whatever the file says.
- `somebody else has set that of the site`: the site keeps it as well.

In the last two cases only a new store takes the time zone of the file. The old store has the journal, the fault events and
the record of the values on the equipment, and the new one does not. [Stop the node](#stop-the-node), see that the log says
`claims_left=0`, give `[store]` a new `path`, and keep the old file.

### When a part fails

Each part of the node but the store shows all the time that it goes on. When a part no longer does, or ends without being
asked, the node reports it with an `ERROR` line.

- **The driver, command authority, the collection or a scan thread:** the node cannot go on without it. It
  [ends itself](#when-the-node-ends-itself): at once after an end, and after 10 seconds when the part hangs.
- **The API, the `loader`, the `state writer` or the event recorder:** the node starts another one, after 1 second at
  first. The wait doubles with each failure, up to a minute. One that hangs is replaced after 30 seconds, but not the API
  when [no thread is left](#when-the-api-no-longer-answers) for the next one. The node goes on all the time and keeps its
  values. These times are [settings](/configure/settings/), which nobody can change yet.

After its fourth failure in 10 minutes the `loader`, the `state writer` or the event recorder is **parked**: it stays down
until you start the node again. It is parked as well when two of its threads hang at the same time, whatever they wait for.
The event recorder is also parked when it holds the store for too long twice in 10 minutes.

The API is never parked. While it is down, nobody can see a point, write a value or end a write. The node keeps its port,
so a request that you send then waits for the next API. If the node starts none, the request [gets no
answer](#when-the-api-no-longer-answers). A request or a stream that was under way ends without a word, but
a write that had begun goes on and can still come into force. Send a command again with the same key then: it is never
written twice. If a client still waits, such as one that connected in the moment when the API hung, let it connect again.

A slow disk is no failure of the event recorder: it stays, waits up to a minute, and tries again. When a single call to the
disk takes longer than 30 seconds, the node replaces the event recorder or the `state writer` that waits for it. That is none
of the four failures, but the wait before the next start doubles as after a failure. When the disk hangs while a part is
being started again, the API among them, the node waits for the disk and starts no other one.

If you have asked for a stop already, the stop goes on without the part that failed, and nothing is started again.

| `cause` | `after` | What happened |
| --- | --- | --- |
| `started` | `running` | The part is up. |
| `silent` | `stalled` | The part has not moved for 10 seconds, or 30 seconds for the event recorder, the `loader`, the `state writer` and the API. |
| `moved_again` | `running` | The part goes on. |
| `ended_unasked` | `backing_off` | The part ended by itself. The node waits before it starts the part again. |
| `held_the_store` | `backing_off` | A change of the part held the store for more than 2 seconds, and the disk was not the reason. |
| `given_up` | `backing_off` | The part hung, and the node will start another one in its place. A slow disk is the reason when the line `a part of the node held the store for long` comes with it. |
| `start_failed` | `backing_off` | The part did not start. The node will try again. |
| `back_off_over` | `starting` | The wait is over, and the part is being started. |
| `too_many_failures` | `parked` | The part failed a fourth time in 10 minutes. |
| `too_many_hang` | `parked` | Two threads of the part hang at the same time. |
| `held_the_store_twice` | `parked` | The part did what `held_the_store` says a second time in 10 minutes. |
| `node_stops` | `stopping` | The node stops, and it is the turn of this part. |

A slow device does not make a part `stalled`. A write or a release is several calls to the device, and each call may take
15 seconds. The part shows that it goes on until the call has its answer or these 15 seconds are over. So a part that
hangs in a call shows after about 25 seconds and not after 10.

While the `loader` is down, the fault rules that run go on. A rule that waits for it finds no fault and says `loading`.
The `state writer` stores the last states of the fault rules when the node stops. Without it they are not stored, and
nothing else is lost.

While the event recorder is down, the fault rules go on, but **no fault event is stored**. The API says `ended` for each
rule. The next recorder stores the events that waited. If too many waited, the next event says how much is missing before
it.

If the `loader`, the `state writer` or the event recorder is `parked`, or the API fails again and again:

1. For the API, look at `cause` in the line `a part was not started` first. If it names the disk or the port, put that
   right. The node tries again by itself within a minute.
2. Otherwise [stop the node](#stop-the-node) and start it again.
3. If the part fails again, report it as a defect of the node. Add the lines with its name, such as `part=loader`. For the
   `loader`, add the names of the rules that say `loading` or `parked` too.

### When the API no longer answers

The API takes your connection and never answers, and the log has the line
`the runtime of the services does nothing any more, so the API answers nobody`. Something hangs in every thread that the
API could run on, and the node starts no other API then. That is a defect of the node.

**The building is not affected.** The fault rules go on, the node reads the equipment, and each value that it holds stays until
its time is over. But nobody can write a value or end one before that.

1. [Stop the node](#stop-the-node). That works as always, and releases every value that the node holds. The exit code is 1,
   because the API did not stop in time.
2. Start it again. The API is back.
3. Write the values again that you still need.
4. Report it, with the lines of the log from before that line.

If the log does not have the line, the API may still come back by itself. Wait a minute, and look for
[a part that fails](#when-a-part-fails).

### When the node ends itself

The node ends itself with exit code 3 when it cannot go on. It releases nothing then, because the part that failed may be
the one that releases. **Every value that the node still holds stays on the equipment**, also after its time is over,
until the node runs again.

1. Start the node again as soon as you can, also when you wanted it stopped. A service manager can do that for you: let it
   start the node after exit code 3.
2. The node finds its values in the store and [looks at the device first](#after-a-loss-of-power).
3. If you wanted the node stopped, wait for the line `the node runs` and [stop it again](#stop-the-node). That releases
   the values.
4. Keep the last lines of the log. One of them says why the node ended:

   | Line | What failed |
   | --- | --- |
   | `the node cannot go on without a part that failed` | The part that `part` names. |
   | `the stop does not come to its end` | A stop. `part` is the part that was being stopped. |
   | `nobody watches the parts of the node any more` | What looks for parts that hang. |
   | `the task that runs the node failed` | What starts and stops the parts. The line `a panic` before it has the cause. |

If the node ends with 3 again and again, it cannot take care of its values:

1. Turn off what starts the node again.
2. In the log of the last start, look for the points that may still hold a value of the node. Each of these lines names
   one as `point`:

   - `the ledger has a claim from before this start`: a value from an earlier start.
   - `a write is accepted`: a value that this start wrote, or was about to write.

   If the log of that start has neither line, it may have ended before it read its ledger. Look in the log of the start
   before it then.
3. Release each of these values on the device yourself. Leave out a write that has the line `a write has ended` with the
   same `claim`.
4. Report it as a defect of the node, with the last lines of the log.

If these lines have `part=scan thread` and `cause="silent"` each time, the fault rule hangs in its computing. The node runs
only [one rule](/configure/write-the-configuration-file/#rule) so far and does not start without it, so no change of the
configuration file helps. Say in the report which rule it is, and what its points read at that time.

### Follow a write

Each write has a line for each thing that happens to it. They have the same `claim`, which is the `id` in the
[answer to the command](/api/command-a-point/), with the `point` and the `level`.

A write that goes well has four lines: `a write is accepted`, `a write is sent`, `a write is to end` and
`a write has ended`.

| Line | What it tells |
| --- | --- |
| `a write is accepted` | The store has it, and the node now asks the device. `reason` has the first 64 characters of the reason, and `reason_length` counts all that the node keeps of it. |
| `a write is refused` | The node sent no value. `rule` is the [code of the refusal](/api/command-a-point/#if-a-command-is-refused). There is no `claim` when the node could not keep the refusal, for example because its store cannot be read. |
| `a write is sent` | The device holds the value. With `outcome="shadowed"` a stronger priority decides, and `shadowed_by` is that priority. |
| `a write is unconfirmed` | The node does not know whether the value is there, and looks again. The device did not answer, or it took the value and does not show it yet. |
| `a write has landed` | The node looked again, and the value is there. |
| `a write has failed` | The value is not in force. [`cause`](#why-a-write-ends) says why. This is the last line of the write, unless `a write is to end` came before it. |
| `a write is shadowed`, `a write is in control` | A stronger priority decides from now on, or none does any more. If the device did not answer when the node ended, the next start says once which of the two it is, also when nothing has changed. |
| `a write is to end` | The node releases the value now, or as soon as the device answers. If a later write has taken its place and lands, there is nothing to release. [`cause`](#why-a-write-ends) says why, and a release with a reason has `reason` and `reason_length` too. |
| `a write has not ended for a day` | The node could not release the value for 24 hours. Look at the device. |
| `a write has ended` | The node holds nothing for this write any more. [`cause`](#why-a-write-ends) says why. `outcome` says what had come of the write. `failed` means that it was to end before the device had confirmed it, and that it never landed. |
| `a write is in force again` | A later write took its place, and is not in force. `state` says how this one stands now. |

No line has the value or the name of the person who wrote it. The
[claim](/api/command-a-point/#see-what-came-of-it) has both.

A command that never gets as far as the point has no line: one that the API cannot read, that names no point of the
node, or that is over a limit such as `commands_per_minute`.

### Why a write ends

| `cause` | What happened |
| --- | --- |
| `released` | Somebody released it, or the node was stopped. |
| `expired` | Its time was over. |
| `restarted` | The machine started again, or nobody knows whether it did, and the node could not tell from a [trusted clock](#keep-the-clock-right) how much time the value had left. |
| `replaced` | A later write on the same point took its place. |
| `replaced_by_another_writer` | Another system wrote to the same priority. The node leaves that value alone. |
| `lost` | The device had lost the value, for example after a restart. The node does not write it again. |
| `write_failed` | The device refused the value, or took it and does not show it. |
| `write_not_confirmed` | The device never confirmed the value, and it is not there. |

## When the node does not start

The line `the node does not start` gives the cause:

| Cause | What to do |
| --- | --- |
| `it cannot take the port of its API` | Another program has the address. Stop it, or change `address` in `[api]`. |
| `another node has the store open` | Two nodes cannot share a store. Stop the other one, or give this one a `path` of its own. |
| `the store cannot be locked` | The folder of the store is not there, or the node may not write in it. |
| `the store cannot be opened` | The file belongs to another program, is damaged or has a table of another shape, or the disk is full. The words after the colon say which, and what to do. [What to do with the store](#when-the-store-cannot-be-used) depends on them. |
| `the site configuration in the store cannot be read`, `the node cannot run the site`, or any other cause that names the site or a draft | The configuration file cannot become the site revision that the node runs by. The line says what is in the way and what to do. Do it in that order. A copy of the store comes last, because you lose something with it. Such a start releases nothing: if the last run left a value on the equipment, it stays there until a start gets through. |
| `the start cannot record what the node file says of the allow list, the level table and the commands per minute` | One of these three [has changed](#what-the-store-keeps-of-each-start-and-stop), or the store has no record of them yet, and it does not take one now. The cause can also be that the store cannot be read, and then the file need not have changed. The node commands nothing without the record. The words after the colon say what is in the way and what to do. Such a start releases nothing: if the last run left a value on the equipment, it stays there until a start gets through. |
| `this start cannot be counted` | The disk is full or fails, or somebody has changed the store. Read the words after the colon. When it is the disk, make room and start the node again. |
| `command authority does not start`, `the fault events in the store cannot be opened`, or `the claims in the store cannot be opened for the API` | Read the words after the colon. [What to do with the store](#when-the-store-cannot-be-used) depends on them. |
| `the store does not take what the fault rule runs with` | The node stores the program and the binding of the rule before the rule runs. The words after the first colon say why it could not. If the disk is full, make room. If another connection keeps the store busy, the node has waited 5 seconds for it: close the program that has the store open. Then start the node again. With any other words the store itself is damaged or was changed, and starting again does not help: [put back a copy of the store](#put-back-a-copy-of-the-store). Without a copy, look at [what is still on the equipment](#when-the-store-cannot-be-used) before you give the node a new `path`. As at any stop, the node has released the values that it held, and `claims_left` counts those that are left. |
| `the disk did not answer in time` | The disk took more than 20 seconds for one step. Look for a program that keeps the store busy, or a disk that fails. |
| `the clock of the system did not answer in time` | The system took more than 20 seconds to say what time it is and whether that is right. Start the machine again. If that does not help, look for a fault of the machine or its system. |

### When the store cannot be used

The old store may still have values that are on the equipment. Release them before you give the node a new `path`. A node
with a new store does not know of them.

Look at the last lines of the log from the last time that the node ran:

- `claims_left=0` means that, as far as the node knows, no command of its own is left on the equipment.
  [A value that the node does not count as its own](#a-value-that-the-node-does-not-count-as-its-own) can still be there.
- With another number, look for the lines with `a claim`, such as `a claim is not released`. Each one names a point that
  may still hold a value of the node. Release it on the device yourself.
- Without a number, nobody knows. Look at every point in the `allow_list`.

Do not go by the exit code. It is 1 also when every value was released and the store could not record that.

| Words after the colon | What it means | How to release the values |
| --- | --- | --- |
| `has another shape than this node's` | Another version of the node made the store, or somebody changed the table that the line names. | Run the version that made it with the old store, and stop it. If that version refuses the store with the same words, no version can start with it. This is so when v0.1 was started on a store of v0.2.0. Move the store away with its `-wal` and `-shm` files and start the node with a new one: the line `a slot of the node holds a value without a claim` names each value that is still there on a point of the `allow_list` whose device answers. Look at every other point on its device. Release each value on the device yourself. If a person changed the table, do the same. |
| `the start counter of the node store has its highest number` | Somebody changed the store. No node can start with it any more. | Release them on the device yourself. |
| `the last entry of the node journal` | Somebody changed the store. No node can start with it any more. | Release them on the device yourself. |
| `database disk image is malformed` | The file is damaged, and no version can read it. | Release them on the device yourself. |
