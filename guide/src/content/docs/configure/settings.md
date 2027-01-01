---
title: Look up a setting
description: See the settings of the node, such as how long it waits for a part that hangs, with the default and the bounds of each.
sidebar:
  order: 11
---

The table has the settings of the node, each with its default and its bounds. Nobody can change a setting on a running node
yet.

Every node works with the defaults. The time zone is the exception: each site has its own, and you can
[set it with a restart](#set-the-time-zone).

Your devices, points and command levels are not here. They stand in the
[configuration file](/configure/write-the-configuration-file/).

| Setting | Default | Bounds | Safer |
| --- | --- | --- | --- |
| `supervision.service.restart_count`<br>How often the node starts a part again that keeps failing, within the time in the next row. After one more failure the part stays down until you start the node again, but the API is always started again. You cannot change it yet. | 3 | 1 to 20 | Neither |
| `supervision.service.restart_window`<br>The time within which the failures of a part are counted together. When a part has worked for this long, the next wait is the first one again. You cannot change it yet. | 10 minutes | 1 minute to 2 hours | Neither |
| `supervision.service.back_off_first`<br>How long the node waits before it starts a failed part again for the first time. The wait doubles with each further failure. You cannot change it yet. | 1 second | 100 milliseconds to 30 seconds | Neither |
| `supervision.service.back_off_ceiling`<br>The longest that this wait gets. You cannot change it yet. | 1 minute | 1 second to 15 minutes. For `api`: 1 second to 1 minute | Neither |
| `supervision.service.stall_limit`<br>How long a part may give no sign that it goes on. After that the node replaces it. You cannot change it yet. | 30 seconds | 10 seconds to 10 minutes. For `event_recorder`: 18 seconds to 10 minutes | Neither |
| `runtime.warming_limit`<br>How long after its first run a fault rule may wait for a usable value of each input. After that it says `unable_to_start` and keeps trying, so with a lower value you learn sooner that the rule does not work. You cannot change it yet. | 5 minutes | 1 minute to 1 hour | Lower |
| `site.time_zone`<br>The time zone of the site, by its IANA name, such as `America/Chicago`, or `Etc/UTC` for UTC. It comes from `time_zone` in the [configuration file](/configure/write-the-configuration-file/#site). You can change it [with a restart](#set-the-time-zone). | `Etc/UTC` | At most 64 characters: the letters a to z, large and small, digits and + - . _ / | Neither |

- **Default** is the value that the node comes with.
- **Bounds** say which values a setting may have once you can change it. The node will refuse any other value. It will not
  take the nearest one instead.
- **Safer** says whether a lower value is the safer one. With "Neither", no direction is safer.

## The parts that the node starts again

The settings that begin with `supervision.service` are for four parts of the node: the API, the event recorder, the
`loader` and the `state writer`. [When a part fails](/configure/when-a-part-of-the-node-fails/#when-a-part-fails) says
what each one does, and what you can do.

Two of them have tighter bounds than the others:

- **`api`** is the API. While it is down, nobody can see a point, write a value or end a write. So the longest wait
  that is allowed for it is shorter.
- **`event_recorder`** is the event recorder. A slow disk can hold it up for some time, and that is no failure. So the
  lowest stall limit that is allowed for it is higher. The default is the same for all four.

## Set the time zone

The time zone comes from `time_zone` in the [configuration file](/configure/write-the-configuration-file/#site). The node
reads it only when it starts, so a new one counts from the next start on.

If the file names none, the site keeps the zone that it has. A new site then has the default.

**What this changes in the building:** the stop releases every value that the node holds. After the start, command again
what you still need.

1. Write the new zone into `time_zone` in `[site]`.
2. [Check the file](/configure/write-the-configuration-file/#see-what-a-start-would-change). The check says whether the node
   knows the zone, and whether the start would use it.
3. [Stop the node](/configure/run-and-stop-the-node/#stop-the-node), but only when the check accepts the file. With a file
   that is refused the node does not start again, and the building is without it.
4. Start the node again with the file.

If the site does not take the zone of the file,
[see why it keeps its own](/configure/keep-the-clock-and-the-time-zone-right/#when-the-site-keeps-its-time-zone).
