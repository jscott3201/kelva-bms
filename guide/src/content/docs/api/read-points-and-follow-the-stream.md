---
title: Read points and follow the stream
description: Ask the node's API for points and fault events, and follow both as they change.
---

The API gives what the node knows of a point, what its fault rules said, and a stream of both as they
change. Every operation on this page reads, and none sends anything to a device. To write a value, see
[Command a point and release it](/api/command-a-point/).

:::caution[For the simulator only]
There is no sign-in yet, so this version of the API is for the simulated building and not for a real
one. It listens on loopback, which only programs on the same machine can reach.
:::

[Run the node](/configure/run-and-stop-the-node/) first. The steps use [curl](https://curl.se) and the address
`http://127.0.0.1:8470`. Put the address and port of your node in its place.

## Read a point

1. List the points to find the id of the one you want:

   ```bash
   curl http://127.0.0.1:8470/api/v0/points
   ```

   A page has 100 points. Add `?limit=` for another length, from 1 to 500. When `next` is not null,
   ask again with `?after=` and that id.

2. Read the point by its id:

   ```bash
   curl http://127.0.0.1:8470/api/v0/points/pt_00000000000c1g60r30c1g60r3
   ```

   The answer holds the value with its unit, and how old it was in milliseconds:

   ```json
   "state": {
     "quality": "ok",
     "value": {
       "kind": "number",
       "number": 14.25,
       "unit": { "code": "DEG_C", "scale": "absolute" }
     },
     "age_ms": 120,
     "unit_stated": false
   }
   ```

Look at `quality` first. Only a point that is `ok` has a `value`:

| `quality` | Meaning |
| --- | --- |
| `ok` | The value passed every check and is young enough to use. |
| `stale` | No new value came in time. |
| `bad` | The last value was refused. `cause` says why. |
| `down` | The device does not answer. |
| `never_read` | No value has come since the node started. |
| `disabled` | The point is not collected. |

A point that is stale, bad or down can have a `last_good` value with its own age. Nobody knows whether
it is still true, so show it as old and never act on it.

`unit_stated` stands beside the value of an `ok` point and beside a `last_good` one. It is true when the device did not say
the unit of the number, and a person
[stated it in the configuration file](/configure/write-the-configuration-file/#state-a-unit-that-the-device-does-not-say).
Show that beside the number. The `value` in the answer about a command has no such mark.

### Keep a value

A value gets older while you hold it. Count that yourself:

1. When the answer arrives, start a clock of your own that never goes back, such as
   `performance.now()` in a browser.
2. Add the time on that clock to `age_ms`.
3. Treat the value as stale once the sum is over `stale_after_ms`.

Do not subtract `at` from the time of your computer. The two clocks can differ, and either can be set.

The way to you takes time too, and nobody counts it. So a value is at least as old as the sum. Read what
comes at once: a message that waits in a buffer gets older without a sign.

## Read the fault events

1. Get the events, oldest first:

   ```bash
   curl http://127.0.0.1:8470/api/v0/events
   ```

2. While `more` is true, ask again with the `id` of the last event:

   ```bash
   curl "http://127.0.0.1:8470/api/v0/events?after=4.1.1800000040000000"
   ```

The number of an event is its `sequence`. A later event has a higher number, but not always the next one, because
the node numbers other records along with the events. Whether something is missing, `missing_before` says.

A rule says `fault`, `clear` or `not_evaluated`. The last one is not `clear`: nobody knows whether there
is a fault, and `reason` says why.

A rule measures how long something lasts, so it starts fresh whenever it may have missed something. It
then says `not_evaluated` with the reason `restarted` until it has run for long enough. In an event,
`run.began_because` says why the rule last started. After a
[short stop of the node](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-goes-on-after-a-short-stop) a
rule can go on without a fresh start.

| `began_because` | Meaning |
| --- | --- |
| `load` | It is the first run since the node started. |
| `restored` | The node was stopped in good order for so short a time that the rule missed nothing. It goes on with what it remembered. |
| `inputs_back` | An input had no usable value, and now every input has one. |
| `input_gap` | The rule had no new reading of an input for longer than the input may be silent, or the node lost its subscription to it. |
| `clock_step` | The clock of the node jumped forward, as after a virtual machine was paused, or a rule found that time went back. |
| `frame_missed` | The rule did not run at a moment when it should have. |
| `frame_late` | The rule ran too late to count. |
| `panicked` | The rule failed inside the node, and the node built it again. |
| `not_continuous` | Something else was missed. |

After a lost subscription or a jump of the clock the rule first waits for a new reading. Until then it says
`input_held` with the cause `stale`, also when the point itself is still `ok`.

### See what a rule made of its last state

When you [stop the node](/configure/run-and-stop-the-node/#stop-the-node), it stores the last state of its rules. After
the next start, `run.stored_state` in an event says whether the rule went on from that, or why it started fresh. Each
event has it from the first time that the rule runs until it starts fresh for another cause. In the others it is null.

`gap_ms` in it is the time from the last run of the rule before the stop to the next moment at which it could go on. A
moment that comes much sooner than one period after that last run does not count, because the rule would take it for a
whole period. A rule that starts fresh runs at that moment all the same, so its first run can be earlier than `gap_ms`
says. `gap_ms` is null unless the code is `restored` or `gap_too_long`.

| `stored_state.code` | What happened |
| --- | --- |
| `restored` | The rule went on with what it remembered. |
| `no_snapshot` | The store had no state of the rule. The rule is new here, its equipment has a new `id`, no stop has been in good order yet, or the last one [kept nothing of it](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-goes-on-after-a-short-stop). |
| `not_the_last_stop` | The state was from an earlier stop. Since then the node crashed, the machine lost power, a [start failed](/configure/when-the-node-does-not-start/) after the line `this start has its number`, or a stop could not store a new one. |
| `gap_too_long` | The time in `gap_ms` was so long that the rule may have missed something. After a restart of the machine that can be so after a short stop too: the first moment came too soon to go on at, and the next one too late. |
| `gap_unknown` | Nobody can tell how long the rule was away. The machine started again and its clock was not trusted, or time may have been lost. On systems other than Linux nobody ever can. A rule has this code there when no other row of this table kept it from going on before. |
| `other_instance` | The program of the rule, one of its points or a setting of its inputs has [changed](/configure/when-a-fault-rule-finds-nothing/#when-a-fault-rule-goes-on-after-a-short-stop) since the stop. |
| `other_engine_version` | Another version of the node stored the state, with another engine for the rules. |
| `damaged` | The state could not be read, the store did not give it in time, or it was not as the node had stored it. In the first two cases the log has the line [`the last state of a fault rule cannot be read, so the rule starts fresh`](/configure/read-the-log/), which gives the reason. If you did not alter the store, look for errors of the disk. |
| `refused_by_engine` | The engine did not take the state, or the rule failed before it had run once with it. The log has the line [`a fault rule does not go on from its stored state`](/configure/read-the-log/), which gives the reason. |
| `class_starts_fresh` | A rule of this kind always starts fresh, such as one that counts events. |

### Know what an event does not say

An event says what a rule said then. For what it says now, read `rules` in the same answer. There `now`
can be `unknown`, for example after a restart or when the rule no longer runs.

Look at three things before you take a list without a fault for good news. The first is
`ends_before_unreadable`. When it is true, the list ends early because the next event cannot be read. Ask
for that event with the last `id`, and the refusal has its number. Ask with `?after=` and that number to go
on. When the refusal is `events_unavailable` instead, the file of the events is damaged there or the disk had an
error. Then the list cannot go on from that place. New events are still stored, and a stream that begins with now
has them. When the damage is among the newest events, no stream has them either: its `event_log` says `unavailable`.

The second is `event_log`. It says whether the events got into the store:

| `event_log.is` | Meaning |
| --- | --- |
| `all_stored` | Every event that the node found since it started was stored. |
| `not_all_stored` | Events are missing in the store, or may be. |
| `unavailable` | The events cannot be read now. Only the stream says this: the list is refused instead. |

When it is `not_all_stored`, these say why:

- `events_waiting`: so many events are not stored yet. They come later.
- `events_lost`: so many were given up. They never come.
- `frames_dropped`: a rule ran so many times and nobody took down what it said.
- `file_is_gone`: the file of the events was deleted, moved or replaced. No new event is stored.

The third is `now` of each rule in `rules`. When it is `unknown` with the code `ended`, nobody takes down what the rule
says, and it may be in fault. `event_log` can still say `all_stored`, because it counts only what the event recorder found.
The node [starts the event recorder again](/configure/when-a-part-of-the-node-fails/#when-a-part-fails) by itself,
unless it is parked.

`all_stored` does not say that every event can be read. A disk can damage one later. You hear of it when you
get there: by `ends_before_unreadable` in the list, and by an `unreadable_event` in the stream. A stream that
begins with now does not look back, so read the list for what was before.

Two marks change what an answer is worth:

- `out_of_service_input` is true when the answer rests on a value that may have been set by hand.
- `missing_before` tells whether something is missing between an event and the one before it. Unless it
  is `nothing`, a fault may have come and gone there.

## Follow the stream

1. Open the stream:

   ```bash
   curl -N http://127.0.0.1:8470/api/v0/stream
   ```

   It is a stream of Server-Sent Events. The first message is a `snapshot` of every point and rule. After
   that comes only what changes. The node looks once a second.

2. To go on after a break, send the last `id` that you got:

   ```bash
   curl -N -H "Last-Event-ID: 4.1.1800000040000000" http://127.0.0.1:8470/api/v0/stream
   ```

   You get a new snapshot at once, and after it the fault events that you missed. `newest` in the snapshot
   is the number of the newest event. You have them all when your last event has this `sequence` or a higher
   one. Count an `unreadable_event` too.

Without an `id` the stream begins with now. There is one exception. When the events could not be read since
the node started, you get all events since then, once they can be.

These are the messages:

| Message | What to do |
| --- | --- |
| `snapshot` | Replace everything you hold of points and rules. |
| `changes` | Replace the points and rules that it names. |
| `fault_event` | Add `event` to your events, unless you have one with its `id`. They come in their order. |
| `unreadable_event` | Show that there is an event that cannot be read. |
| `event_log` | Unless it says `all_stored`, show that your events may have gaps. |
| `reset` | Drop your events and read them again. The node does not know your last `id`. A snapshot follows. |
| `heartbeat` | Every point and rule still stands as you were last told. It comes every 15 seconds. |
| `closing` | Connect again. `code` says why the stream ends. |

:::caution[An event can be older than what you know]
The events that you missed come after the snapshot, between the changes. Some can be hours old. Never
take the answer in `event` for how things stand. `now` in the same message says what the rule says now, and
is never from before the event.
:::

You can get an event a second time:

- One in the `last_events` of a snapshot can come as a `fault_event` too. `last_events` holds the last
  event of each rule.
- The `id` of a snapshot can be `0`, when more than 100 events at the end cannot be read. If you come back
  with it, every event comes again.

A snapshot has an `event_log` of its own, with the meanings above. Points and rules never wait for the
events. While the events cannot be read, `event_log` says `unavailable`, `newest` is null and the rest goes
on. Once they can be read again, an `event_log` message has the new `newest`, and every event up to it comes.

A damaged part of the file stops only a stream that has to read it. That one stays `unavailable`. Open a
stream without an `id` to get the events from now on.

A disk that hangs is noticed after up to 9 seconds. Until then `event_log` still says what it said before.
The `at` in a message is the time of the points and rules. It does not say when the events were last read.

When nothing comes for 30 seconds, treat everything you hold as unknown and connect again. The stream
also ends for a client that takes nothing for 10 seconds.

## If a request is refused

A refusal is a JSON document with a `code` that stays the same, and a `detail` for people to read:

```json
{
  "type": "https://kelva.example/errors/unknown_point",
  "title": "The node has no such point",
  "status": 404,
  "code": "unknown_point",
  "detail": "The id has the right form, and no point has it.",
  "sent_to_device": "no"
}
```

`sent_to_device` says whether a write went to a device: `no`, `yes` or `unknown`. It is always `no` for an
operation that reads.

`foreign_host` means that the address in the request is not the node's own. Use `127.0.0.1` or
`localhost` with the port. `foreign_origin` means that a web page from somewhere else made the request,
and the node answers none of those.

Two refusals have no document:

- A request that is not proper HTTP, or whose head is over 64 KiB or 256 lines, gets a status alone.
- A connection that sends no whole request head within 10 seconds is closed without an answer.

## What the node can carry

At most 8 streams and 128 connections are open at once. `too_many_streams` and `too_many_connections` say
that there is no room. A request that is no stream lasts 60 seconds at most.

These limits are for all programs together. One program on the same machine can use them up and keep
others out, until there is sign-in.

The [API reference](/reference/) lists every operation, message and code.
