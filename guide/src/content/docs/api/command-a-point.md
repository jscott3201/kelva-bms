---
title: Command a point and release it
description: Write one value to a point for a time, see what came of it, and let the point go again.
---

You can write one value to one point over the node's API. The node sends it to the device, reads it back
and tells you what came of it. The value goes away by itself after 4 hours, or when you release it.

:::caution[For the simulator only]
There is no sign-in yet, so this version of the API is for the simulated building and not for a real
one. Any program on the same machine can command a point. You give a name with each command, and
**nobody checks it**.

The node writes only to a device whose address is on loopback, such as `127.0.0.1`. It reads a device at any other
address, and refuses every command to it.
:::

[Run the node](/configure/run-and-stop-the-node/) first. The steps use [curl](https://curl.se) and the address
`http://127.0.0.1:8470`. Put the address and port of your node in its place.

## Send a command

**What this changes in the building:** the equipment follows the value as soon as the device has it. The node
writes it at the level `operator`, which is priority 8 unless your site has another number. A stronger level on
the device still wins. To undo it, [release the claim](#release-it).

1. Make a key for this command. Any text of 1 to 128 visible ASCII characters will do, if you use it for no
   other command. The tool `uuidgen` makes one. On Debian and Ubuntu it is in the package `uuid-runtime`:

   ```bash
   KEY=$(uuidgen)
   ```

2. Send the command to the point:

   ```bash
   curl http://127.0.0.1:8470/api/v0/points/pt_0000000000040g2081040g2081/commands \
     -H "Content-Type: application/json" \
     -H "Idempotency-Key: $KEY" \
     -d '{
       "value": {
         "kind": "number",
         "number": 21.5,
         "unit": { "code": "DEG_C", "scale": "absolute" }
       },
       "level": "operator",
       "by": "Ada",
       "reason": "The rooms on the north side are too cold.",
       "ends": { "after_ms": 7200000 }
     }'
   ```

   Use the unit that the point has when you [read it](/api/read-points-and-follow-the-stream/#read-a-point).
   The node converts nothing. A point that is on or off takes
   `{ "kind": "boolean", "boolean": true }` without a unit.

3. Look at `outcome` in the answer, and keep the `id`:

   ```json
   "id": "cl_01mcc5rm00040g2081040g2081",
   "outcome": { "is": "applied" },
   "ends": {
     "after_ms": 7200000,
     "left_ms": 7199800,
     "at": "2027-01-15T10:00:02.050000Z"
   }
   ```

The answer is a **claim**: the record of one write, from its request to its end. The node keeps every claim,
also one that was refused.

`ends` in the command is optional. Give it `after_ms` in milliseconds, or `at` with a time such as
`2027-01-15T10:00:00Z`. Without it the claim lasts 4 hours. The longest is 7 days.

In the answer, `ends.at` is null when the node did not trust the clock of its machine as it took the
command. Go by `left_ms` then. Just after a restart of the machine, `left_ms` can be null as well, until the
node [knows how much time is left](/configure/run-and-stop-the-node/#after-a-loss-of-power).

## See what came of it

Only an answer with the status 200 is a success. The other three say different things, so do not treat them
alike:

| Status | Meaning | What to do |
| --- | --- | --- |
| 200 | The node read the value in its slot on the device. | Look at `state`. After a repeat with the same key the claim may be `over` already. |
| 504 or 500 | **Nobody knows.** The value may be in force, or come into force. | Read the claim until `outcome` is known. If there is no claim in the answer, send the same command with the **same key**. |
| 502 | The write failed. Its value is not in force. | Read `detail`. Send the command with a new key if you still want it. |
| Any other | This request was refused, and it sent nothing to the device. | Read `detail` and `ask_again_with`. |

With the status 200, `outcome` is `applied`, or `shadowed` when a stronger level is in control. `by_priority`
says which one.

A refusal speaks only of the request that it answers. An earlier one with the same key may have sent its value.
That holds for `key_of_another_request` and `earlier_claim_unreadable` too.

Read a claim by its id, as often as you like:

```bash
curl http://127.0.0.1:8470/api/v0/claims/cl_01mcc5rm00040g2081040g2081
```

`outcome` says what came of the write, and stays once it is known. `state` says how the claim stands now. A write
that was `applied` in the morning can be `over` at noon.

### Ask again without writing twice

A command with the same key and the same body is never written twice, also after a restart of the node. You get
the claim as it stands then, which can be `over`. So after a lost connection, send the same command with the same
key.

While the node runs and the claim is open, it answers such a repeat at once. It does not wait behind another
command, and it does not count for the minute. Until the device has said what came of the write, the answer is
`outcome_unknown` with the claim.

A repeat of a claim that is over or refused waits and counts like a new command. So does the same key with another
body, which is refused with `key_of_another_request`.

Once you have a claim, read that rather than send the command again.

When something is refused, `ask_again_with` says which key comes next:

- `same_key`: the node keeps nothing that stands against this key. Send the same command again.
- `new_key`: the old key does not help. The node keeps this answer for it, or it belongs to another request
  (`key_of_another_request`) or to a claim that cannot be read (`earlier_claim_unreadable`). Change what was wrong,
  and make a new key.

When `retry_after_s` is there, wait for so many seconds first.

## Release it

**What this changes in the building:** the node empties its slot on the device. The next level in use decides
then what the equipment does, or the device's own default.

1. Release the claim by its id, and say who you are:

   ```bash
   curl http://127.0.0.1:8470/api/v0/claims/cl_01mcc5rm00040g2081040g2081/release \
     -H "Content-Type: application/json" \
     -d '{ "by": "Ada" }'
   ```

2. Look at `state` in the answer:

   | `state.is` | Meaning |
   | --- | --- |
   | `over` | The claim has ended. `cause` says why. |
   | `ending` | The release is decided, and the device has not shown yet that the slot is empty. The node goes on trying by itself, if the device is on loopback. |

   `ending` is a success that is not over yet. Read the claim until it is `over`.

3. Look at `is_recorded` too. When it is `false`, the disk of the node takes nothing or is slow at the moment, and a
   restart can forget the release. Read the claim after the restart, and release it again if it has not ended.

When the status is 504, nobody knows how far the release got. Send it again. With 500 and `command_path_ended` the
node releases nothing, and no claim ends, until the node starts again.

You can add a `reason`, and need not. You can release a claim as often as you like, and it needs no key. When
somebody else has written to the slot since, the node leaves that value alone, and `cause` is
`replaced_by_another_writer`.

## If a command is refused

The refusal is a JSON document, as for [every other request](/api/read-points-and-follow-the-stream/#if-a-request-is-refused).
For example:

```json
{
  "type": "https://kelva.example/errors/out_of_range",
  "title": "The value is out of the range of the point",
  "status": 422,
  "code": "out_of_range",
  "detail": "45 is not between 10 and 30.",
  "sent_to_device": "no",
  "ask_again_with": "new_key"
}
```

It has the `claim` too, which is left out here. These are the codes that you may meet first:

| `code` | Why |
| --- | --- |
| `level_table_not_confirmed` | Nobody has confirmed which priority each level has at this site. Nothing is written before that. |
| `point_not_allowed` | The point is not on the list of those that may be written. |
| `not_on_loopback` | The device of the point is not on loopback. The node writes to no other device, and no setting changes that. |
| `held_by_another_system` | The slot holds a value that the node did not write. The node never overwrites it. |
| `earlier_claim_open` | An earlier write on the point may still land. Wait for `retry_after_s`, then use a new key. Without `retry_after_s` the device has to answer first. |
| `device_unreachable` | The device does not answer. Nothing was sent, and nothing is sent later. |
| `too_many_commands` | The node took as many commands as it may in a minute, or others are still waiting. |

The node takes 30 commands in a minute from all programs together, unless its settings say otherwise. A repeat of
an open claim's own request does not count.

The node sends one command at a time. At most 8 wait for that, each for 5 seconds at most.

None of this holds a release back. One thing can: programs that are slow to send or to read, when they hold all
128 connections. The release gets `too_many_connections` then. Send it again.

[Error codes](/reference/errors/) lists every code.
