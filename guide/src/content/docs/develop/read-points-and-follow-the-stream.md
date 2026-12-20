---
title: Read points and follow the stream
description: Ask the node's API for points and fault events, and follow both as they change.
---

The API gives what the node knows of a point, what its fault rules said, and a stream of both as they
change. Every operation here reads. None sends anything to a device.

:::caution[For the simulator only]
There is no sign-in yet, so version 0.1 of the API is for the simulated building and not for a real
one. It listens on loopback, which only programs on the same machine can reach. The `kelva-node`
program does not start the API yet.
:::

The steps use [curl](https://curl.se) and the address `http://127.0.0.1:8470`. Put the address and
port of your node in its place.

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
     "age_ms": 120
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

## Read the fault events

1. Get the events, oldest first:

   ```bash
   curl http://127.0.0.1:8470/api/v0/events
   ```

2. While `more` is true, ask again with the `id` of the last event:

   ```bash
   curl "http://127.0.0.1:8470/api/v0/events?after=4.1.1800000040000000"
   ```

A rule says `fault`, `clear` or `not_evaluated`. The last one is not `clear`: nobody knows whether there
is a fault, and `reason` says why.

An event says what a rule said then. For what it says now, read `rules` in the same answer. There `now`
can be `unknown`, for example after a restart or when the rule no longer runs.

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

   You get the fault events that you missed and then a new snapshot.

These are the messages:

| Message | What to do |
| --- | --- |
| `snapshot` | Replace everything you hold of points and rules. |
| `changes` | Replace the points and rules that it names. |
| `fault_event` | Add the event. Each one comes once, in its order. |
| `unreadable_event` | Show that there is an event that cannot be read. |
| `event_log` | While it says `unavailable`, treat the list of events as incomplete. |
| `reset` | Drop your events and read them again. The node does not know your last `id`. |
| `heartbeat` | Every point and rule still stands as you were last told. It comes every 15 seconds. |
| `closing` | Connect again. `code` says why the stream ends. |

When nothing comes for 30 seconds, treat everything you hold as unknown and connect again. The stream
also ends for a client that takes nothing for 10 seconds.

Values get older between messages. Add the time since `at` to each age, and treat a value as stale once
its age is over `stale_after_ms`.

## If a request is refused

Every refusal is a JSON document with a `code` that stays the same, and a `detail` for people to read:

```json
{
  "type": "https://kelva.example/errors/unknown-point",
  "title": "The node has no such point",
  "status": 404,
  "code": "unknown-point",
  "detail": "The id has the right form, and no point has it.",
  "sent_to_device": false
}
```

`foreign-host` means that the address in the request is not the node's own. Use `127.0.0.1` or
`localhost` with the port. `foreign-origin` means that a web page from somewhere else made the request,
and the node answers none of those.

The file `crates/kelva-api/openapi.json` in the repository describes every operation, message and code.
