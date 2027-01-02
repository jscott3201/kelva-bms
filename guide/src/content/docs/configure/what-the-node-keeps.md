---
title: What the node keeps
description: See what the node stores of its starts, its stops and the changes in between, and when an entry is missing.
sidebar:
  order: 10
---

In its store the node keeps a record of its starts, its stops and what changed in between. This page says what each entry
has, and when one can be missing. The store also has
[the versions of the site](/configure/run-and-stop-the-node/#what-a-start-does-with-a-changed-file).

## What the store keeps of each start and stop

The node store has a journal: a record of what happened, in the order in which it happened. The node never deletes or
changes an entry. The API shows the [fault events](/api/read-points-and-follow-the-stream/#read-the-fault-events) in it.
No page or API shows the other entries yet.

- **Each start** has the versions of the node and of its engine. It also says whether the run before it stopped, ended
  without notice, or that this is not known. Without notice means a loss of power, a kill, a second signal, an
  end with exit code 3, a disk that did not take the last record, or a start that the node gave up because it could not
  find out whether the disk had it.
- **Each stop** has its cause, each part that did not stop in time, and how many values may still be on the equipment.
  `not_stored_before` is how many entries the disk did not take and no later entry tells of: of the parts, of the scan
  threads and of the clock. It is 0 when none is missing. The node asks the disk for the entry of the stop in any case, also
  right after the disk has failed.
- **A part of the node that hangs** has an entry when the node notices it, and one when the part goes on. A part that
  ends without being asked, is started again or is parked has one too. Each entry says how many entries before it the disk did not take. When the node
  [ends itself](/configure/when-a-part-of-the-node-fails/#when-the-node-ends-itself) for a part, there may be no time
  for that entry. The log names the part.
- **A start that publishes a site revision** has two entries: one for the draft that it fills, and one for the revision
  that comes of it. A start with
  [the same site](/configure/run-and-stop-the-node/#what-a-start-does-with-a-changed-file) has neither.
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
  example when the disk is busy. In most cases the [log](/configure/read-the-log/) then says why. It has no line about
  it when the event recorder was [parked](/configure/when-a-part-of-the-node-fails/#when-a-part-fails), was waiting for
  its next start, or did not end in the time that the stop gives it.
- **The clock was set** by more than 2 seconds: the entry has the direction, how far, and why as far as the node can tell.
  The reason is `first_synchronisation` after a start of the machine, `while_the_node_was_down`, or `clock_set` for every
  other.
- **The trust in the clock has changed**: the entry has the state before and after, each with its
  [reason](/configure/keep-the-clock-and-the-time-zone-right/#keep-the-clock-right), and when the clock was synchronised
  last. The first look at the clock after each start of the machine has an entry too. So has the last look of a stop,
  when the clock is synchronised or the journal misses a change. The next start goes on from there.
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
[counts for parking](/configure/when-a-part-of-the-node-fails/#when-a-part-fails) never waits for that hour: it has its
entry at once when the disk has held the part up in the last hour.

A start whose entry cannot be stored does not run.

This version does not check its store by itself. It finds damage when it reads the damaged place, which can be long after
the damage was done.

Some damage it never finds. After a crash or a loss of power, damage in the `-wal` file can take away the newest changes
without any message. So keep
[copies of the store](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store) that were made while the
node was stopped, and more than the newest one.

A stop also stores the last state of each fault rule, such as how long a delay has run. It replaces what the stop before
it stored. The node looks at its clock right before that, and stores no state when it finds that time was lost, for example
because the machine was paused. Only the next start can use these states, and only
[after a short stop](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-goes-on-after-a-short-stop).

If you put the store back from a copy, the next start says how the last run looked in the copy. If the node ran while
the copy was made, that is "without notice", although the run went on.
