---
title: When a fault rule finds nothing
description: Tell a fault rule that still warms up from one that is parked, and get a parked one going again.
sidebar:
  order: 7
---

This page says why a fault rule can find nothing, for example because it still warms up or because it is parked. It also
says how you see which it is, and what to do about a rule that is parked.

## When a fault rule first runs

A fault rule runs once in each of its periods, such as every 5 seconds or every 5 minutes. After a start its first run
can take up to one period. Until then the API says `no_frame_yet` for the rule, and nothing is wrong.

The node spreads the rules over the period, so that they do not all run in the same second. Each rule has a fixed place
in it for each piece of equipment. That place stays the same when you start the node again.

From its first run on the rule says `not_evaluated` while it warms up, unless it
[goes on after a short stop](#when-a-fault-rule-goes-on-after-a-short-stop). So `fault` or `clear` comes later still. The
reason is `loading` while the node builds what runs the rule. That is seldom longer than the first run. If `loading`
does not end, look in the log for lines with `part=loader`, and see
[When a part fails](/configure/when-a-part-of-the-node-fails/#when-a-part-fails).

If an input of the rule has had no usable value 5 minutes after the first run, the reason becomes `unable_to_start`. The
rule keeps trying.

## When a fault rule goes on after a short stop

A rule remembers how long something has lasted, such as a fan that does not start. After a short stop it goes on with
what it remembered, and does not warm up again. All of this must be true:

- You [stopped the node](/configure/run-and-stop-the-node/#stop-the-node), and it ended in order. After a crash or a
  loss of power each rule starts fresh.
- The last run of the rule before the stop was on time and had a usable value for every input. Otherwise the node keeps
  nothing of the rule. If you stop the node twice in a row and the rule did not run in between, it starts fresh.
- The node is back before the next run of the rule is due. A rule that runs every 5 minutes gives you up to 5 minutes, and
  one that runs every 5 seconds seldom goes on.
- Every input of the rule has a usable value at that next run, and was not silent for longer than its
  `stale_after_seconds`.
- No time was lost. The machine was not paused, and nobody set its clock forward.
- The node knows how long it was away. If the machine started again in between, the node needs a
  [trusted clock](/configure/keep-the-clock-and-the-time-zone-right/#keep-the-clock-right) before the stop and after the
  start. On systems other than Linux the node never knows it, and each rule starts fresh.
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

## When a fault rule is parked

A rule with the reason `parked` finds no fault any more until you start the node again. The other rules go on. The log
has one line, `a fault rule is parked`, with the cause in `why`. The API has it in `because`:

| `because` | What happened |
| --- | --- |
| `panicked` | The rule failed twice within an hour. After the first time the log says `a fault rule has panicked`, and the rule goes on. |
| `engine_not_built` | The node cannot build what runs the rule. |
| `engine_build_stalled` | The `loader` hung or failed while it built what runs the rule. The node does not try that again. A rule that still runs goes on, and is parked when it next has to start fresh. That can be days later. |
| `clock_out_of_range` | The rule cannot work with the time that the node counts in, or time went back for it twice within an hour. After the first time the log says `a fault rule has found a step of the clock that nobody reported`, and the rule goes on. |
| `program_unreadable` | The store has a damaged record of the rule's program. The rule has not run since the node started, and starting the node again does not help. [Put back a copy of the store](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store). |

For every reason but `program_unreadable`:

1. Find what the log says of the cause:
   - For `panicked`, read the hour before that line. It has the text of both failures.
   - For `clock_out_of_range`, look in the same hour for the line about a step of the clock.
   - For `engine_build_stalled`, search back for lines with `part=loader` and the `cause` `given_up` or `ended_unasked`,
     or with `after=parked`. They can be much older than the line of the rule.
2. Report it as a defect of the node, with those lines and the name of the rule.
3. [Stop the node](/configure/run-and-stop-the-node/#stop-the-node) and start it again. The rule then starts fresh, and
   is parked again if the cause is still there.

## When the program of a rule cannot be read

The store keeps the program that each rule runs with, so that you can always find out what ran. If the disk or a person
has damaged that record, the node starts and parks the rule with `program_unreadable`. The log has the line
`what the store has of the fault rule's program cannot be read`, and `error` says what that is. The API answers, commands
work, and the node keeps the values that it holds. Only the rule finds no fault.

What helps is [a copy of the store](/configure/when-the-node-does-not-start/#put-back-a-copy-of-the-store) from before
the damage.
