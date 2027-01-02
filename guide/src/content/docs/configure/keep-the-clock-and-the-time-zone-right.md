---
title: Keep the clock and the time zone right
description: Let the node trust the clock of its machine, and see which time zone data it uses and why.
sidebar:
  order: 4
---

Run a time service on the machine of the node, so that the node can trust the clock. This page also says why the node
uses its time zone data, and what to do when the site keeps another time zone than that of the configuration file.

## Keep the clock right

The node never sets the clock of its machine. It asks Linux once a second whether a time service keeps the clock right,
and trusts the clock only if something speaks for it. No other system has that answer.

**What this changes in the building:** after a restart of the machine, a value stays until its time is over only if the
node trusts the clock. Without that the node
[releases the value](/configure/run-and-stop-the-node/#after-a-loss-of-power).

1. Run a time service on the machine, such as systemd-timesyncd or chrony.
2. If it is chrony, look for a line with `rtcsync` in its configuration file. If it is not there, add it and start chrony
   again. Without it Linux never says that the clock is right.
3. Start the node, and wait for the line `the clock is trusted` with `reason="synchronised"`. After a start of the
   machine that can take a few minutes. Each start of the node has a line that says how the clock stands.

The lines `the clock is trusted`, `the clock is not trusted yet` and `the clock is not trusted` have a `reason`. The node
trusts the clock with the first three of these, and with none of the others:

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
| `before_the_journal` | The same, and the chip or the clock is more than 30 minutes earlier than the last entry in the [journal](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop) from before the machine started. | Set the clock. |
| `journal_unreadable` | The same, and an entry of the journal that the node needs to judge the chip cannot be read. | Look for errors of the disk, and at the time service. Without a time server, set the clock a minute off and then right again while the node runs, and restart the machine. |
| `stepped` | Somebody has set the clock by more than 2 seconds, and it was not synchronised after that. | Look at the time service. |
| `too_long_ago` | It was synchronised more than 7 days ago. | See why the time service does not reach its server. |

The line `the clock was stepped` has a `reason` of its own. It says how the clock came to be set:

- `first_synchronisation`: the time service set it, for the first time since the machine started. Nothing is wrong.
- `while_the_node_was_down`: it was set while the node did not run.
- `clock_set`: the time service or a person has set it while the node ran.

The node looks at the clock chip once after each start of the machine. To set the clock by hand, use
`timedatectl set-time`, which sets the chip too. It refuses while a time service is switched on, so switch that off with
`timedatectl set-ntp false` first. Then restart the machine: the node trusts the chip only after that. To start only the
node again changes nothing. `date -s` does not set the chip, so what you set is lost with the next start of the machine.

## Why the node uses that time zone data

[`the site has its time zone`](/configure/read-the-log/) has one of these reasons. None of them is an error.

| `reason` | What it means |
| --- | --- |
| `system_is_newer` | The copy of the operating system is newer, and the node uses it. |
| `same_release` | Both copies are the same release. The node uses its own. |
| `system_is_older` | The copy of the operating system is older. The node uses its own. |
| `no_release_declared` | The copy of the operating system does not say its release, so it counts as older. The node uses its own, also after an update of the other. |
| `no_system_files` | The operating system has no time zone files. The node uses its own copy. |

## When the site keeps its time zone

The node replaces the time zone of the site only when it knows that a configuration file has set it. Somebody else may have
corrected it, and an old file must not undo that. The end of `why` in the line `the site keeps its time zone, and the one of
the node file is not used` tells you which case it is:

- `The next start asks again`: this start got no answer in time. Close every other program that has the store open, and start
  the node again.
- `what the store has of that change was altered, or it was too many changes ago`: no start will ever find out who has set
  it. The site keeps this time zone, whatever the file says.
- `somebody else has set that of the site`: the site keeps it as well.

### Release the values before a new store takes the time zone of the file

Of the three cases above, the first one needs no new store.

In the last two cases only a new store takes the time zone of the file. The old store has the journal, the fault events and
the record of the values on the equipment, and the new one does not.
[Stop the node](/configure/run-and-stop-the-node/#stop-the-node),
[see that the log says `claims_left=0`](/configure/when-the-node-does-not-start/#release-the-values-before-you-give-the-node-a-new-path),
give `[store]` a new `path`, and keep the old file.
