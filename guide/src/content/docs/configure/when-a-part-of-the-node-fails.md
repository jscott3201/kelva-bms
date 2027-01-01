---
title: When a part of the node fails
description: See what a failed part means for the building, bring the API back, and start a node again that ended itself.
sidebar:
  order: 6
---

This page says what the node does when one of its parts fails, and what you do then. You bring back an API that answers
nobody, or start a node again that ended itself.

## When a part fails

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
2. Otherwise [stop the node](/configure/run-and-stop-the-node/#stop-the-node) and start it again.
3. If the part fails again, report it as a defect of the node. Add the lines with its name, such as `part=loader`. For the
   `loader`, add the names of the rules that say `loading` or `parked` too.

## When the API no longer answers

The API takes your connection and never answers, and the log has the line
`the runtime of the services does nothing any more, so the API answers nobody`. Something hangs in every thread that the
API could run on, and the node starts no other API then. That is a defect of the node.

**The building is not affected.** The fault rules go on, the node reads the equipment, and each value that it holds stays until
its time is over. But nobody can write a value or end one before that.

1. [Stop the node](/configure/run-and-stop-the-node/#stop-the-node). That works as always, and releases every value that
   the node holds. The exit code is 1, because the API did not stop in time.
2. Start it again. The API is back.
3. Write the values again that you still need.
4. Report it, with the lines of the log from before that line.

If the log does not have the line, the API may still come back by itself. Wait a minute, and look for
[a part that fails](#when-a-part-fails).

## When the node ends itself

The node ends itself with exit code 3 when it cannot go on. It releases nothing then, because the part that failed may be
the one that releases. **Every value that the node still holds stays on the equipment**, also after its time is over,
until the node runs again.

1. Start the node again as soon as you can, also when you wanted it stopped. A service manager can do that for you: let it
   start the node after exit code 3.
2. The node finds its values in the store and
   [looks at the device first](/configure/run-and-stop-the-node/#after-a-loss-of-power).
3. If you wanted the node stopped, wait for the line `the node runs` and
   [stop it again](/configure/run-and-stop-the-node/#stop-the-node). That releases the values.
4. Keep the last lines of the log. One of them says why the node ended:

   | Line | What failed |
   | --- | --- |
   | `the node cannot go on without a part that failed` | The part that `part` names. |
   | `the stop does not come to its end` | A stop. `part` is the part that was being stopped. |
   | `nobody watches the parts of the node any more` | What looks for parts that hang. |
   | `the task that runs the node failed` | What starts and stops the parts. The line `a panic` before it has the cause. |

### Release the values yourself when the node ends again and again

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
