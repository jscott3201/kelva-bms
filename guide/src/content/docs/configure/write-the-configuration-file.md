---
title: Write the configuration file
description: Describe the network, the points, the fault rule and the command levels of one node, and check the file.
sidebar:
  order: 1
---

One file tells a node which device it reads, what it watches, and what it may command. It is a
[TOML](https://toml.io) file. Check it with `kelva-node --check` before you use it.

The file takes one BACnet/IP device and one fault rule. When the check accepts it,
[run the node](/configure/run-and-stop-the-node/) with it.

## Write and check a file

1. Copy the [sample](#sample) to a file on the node, such as `node.toml`.
2. Replace every id with one of your own. [Create an id](/configure/create-an-id/) says how. Two
   sites must never share an id.
3. Change the addresses, the points and the store to those of your site. [Every field](#every-field)
   lists what each one takes.
4. Build the node from the repository root. You need the toolchain from
   [Build from source](/develop/build-from-source/).

   ```bash
   cargo build -p kelva-node
   ```

5. Check the file:

   ```bash
   target/debug/kelva-node --check node.toml
   ```

The check opens no network, sends nothing to a device and changes nothing that is stored, so you can run it beside a node
that is working. It cannot see whether a device or a point is really there.

Beside the store it can leave two files, whose names end in `-wal` and `-shm`. The first is empty, and the second is only
an index of it. The next start uses both. Do not delete files with these names yourself: when a node runs or was killed, the
`-wal` file has what it stored last.

Run the check on the machine that the node runs on, as the user that runs the node or as root. Beside the
file it reads two things there:

- **The time zone files of the machine.** Another machine can have other ones. A time zone that is accepted
  there may be refused here.
- **The store that `path` names,** to say [what a start would change](#see-what-a-start-would-change).

| Exit code | Meaning | Printed on |
| --- | --- | --- |
| 0 | The file is accepted. The output shows each default that was applied, and what a start would change or why the check does not know. | Standard output |
| 1 | The file is refused, or a start with it would be. For a refused file, each line names one mistake with its line and its key. | Standard error |
| 2 | There was no file to check, or the command was wrong. | Standard error |

A refused file prints lines such as these:

```text
line 9, network.port: expected a whole number from 1 to 65535
line 12, device.instance: it is missing, and it has no default
```

The number is the line of the mistake. For something that is missing, it is the line of its table.
Entries of a list count from 0, so `points[2]` is the third point. Correct everything that is listed
and check again, because some checks wait for others to pass.

When the file `has no mistake, but a start with it would be refused`, the store cannot be used, or the file does not
fit what the store has. The check then gives the cause and the advice that the log of the start would have. [When the node does not
start](/configure/when-the-node-does-not-start/) explains them.

### See what a start would change

After you have edited the file of a node, check it before you restart the node. The last lines of the output say
what the start would do with the site:

| Line | What it means |
| --- | --- |
| `A start would change this of the site` | One line follows for each change, as the log of the start will have it. After 100 lines, the rest is counted. Of a name and of a `device_fault_reason` it says only that they changed. |
| `A start would change nothing of the site` | The site in the store is already as the file has it, and a start publishes nothing. |
| `There is no store` | The first start makes the store and publishes the site. If its folder is missing, the line says so: make the folder first. If the path is a link to a disk that is missing, bring back the disk. |
| `The store` … `has no site yet` | The first start with this version of the node publishes the site. But if this version has already run with the store, the store was emptied: do not start the node, and see [what to do](#when-the-store-is-empty-or-gone-and-its-log-is-not). |
| `Not of the file: the site keeps its time zone` | The start would not use the `time_zone` of the file. [When the site keeps its time zone](/configure/keep-the-clock-and-the-time-zone-right/#when-the-site-keeps-its-time-zone) says why. |
| `This check has not looked into the store` | The line gives the reason. Another user owns the store, its owner may not write to it, another program keeps it busy, or a program was killed while it changed the store. Nobody knows then what a start would change, or whether the store would refuse it. |
| `The store` … `is empty, but the log beside it has` … `bytes`, or `is not there, but` | **Do not start the node.** Somebody has emptied, moved or deleted the file of the store, and its `-wal` file has what was stored last, or all of it. A start would begin with an empty store and lose what is in the `-wal` file. [What to do](#when-the-store-is-empty-or-gone-and-its-log-is-not) is below. |
| `Nobody can say now whether a start is refused` | The node cannot use the time zone of the site, and the store did not say in time who has set it. Close every other program that has the store open, and check again before you restart the node. |

**The check reads and compares only the site:** the network, the device, the points, the fault rule and the time zone. It
does not say whether `[allow_list]`, `[level_table]` or `commands_per_minute` are others than at the last start. The same
holds for `interface`, `port`, `path` and `address` of the node itself.

A start can still fail for a reason that the check does not see:

- **Damage elsewhere in the store,** such as in the journal or in the records of the commands. The check does not read them,
  so it can end with 0 when the store is damaged. [When the store cannot be
  used](/configure/when-the-node-does-not-start/#when-the-store-cannot-be-used) says what to do then.
- **The machine,** such as a full disk or a port that another program has.

### Undo a change

Keep the file of before each change, because the node gives you no file back. To undo a change after a start has published
it, start the node with the old file. [What a start does with a changed
file](/configure/run-and-stop-the-node/#what-a-start-does-with-a-changed-file) has the steps, and says what to do about the
time zone.

### When the store is empty or gone and its log is not

The check does not open the store then, and leaves both files as they are.

1. Do not start a node with this store.
2. Copy the whole folder of the store, before anything else.
3. If the store is **empty** and a node still runs with it, [stop the node](/configure/run-and-stop-the-node/#stop-the-node)
   in the usual way and run the check again. The node can write the store back when it ends, but only if the `-wal` file has
   all of it. After a restart of the node, that file mostly has a part.
   - If the check now says what a start would change, or that it would change nothing, the store is back. Start the node.
   - If it says that the store has no site yet, the log is gone too, and nothing of the old store is left. Do not start the
     node, and go on with the next step.
   - If it says the same as before, or that a start would be refused, go on with the next step.

   If the store is **gone**, the node writes nothing back.
4. If somebody has moved the store and the `-wal` file is still there, put back the file that was taken from beside this
   very `-wal` file. Then run the check again.
5. Otherwise
   [look at what is still on the equipment](/configure/when-the-node-does-not-start/#release-the-values-before-you-give-the-node-a-new-path),
   and release it on the device. Only then give the node a new `path`.

**Never put an older copy of the store beside this `-wal` file.** The node would mix the two, and nothing would tell you.

## Confirm the command levels

The level table says at which BACnet priority the node writes for each kind of command. The numbers in
the sample are a starting point. Another system on your site may already use one of them.

While `confirmed` is `false`, the node refuses every write, and the check says so. To confirm the table:

1. Compare the seven numbers with the priorities that other systems on the site write at.
2. Set `confirmed` to `true`.
3. Add `confirmed_by` with your name, and `confirmed_at` with the date and time, such as
   `2026-12-19T14:30:00Z`.

From then on the node may command the points in `allow_list`, and no others. To stop all writes again,
set `confirmed` to `false` and remove the other two lines. The check refuses numbers that the node never
writes at, and an order that is wrong. It cannot know the other systems of your site, so compare the
numbers with care.

## Sample

```toml
# One supply fan on one BACnet/IP device. Replace every id and every address.

[site]
time_zone = "America/Chicago"

[network]
id = "nw_01ma8k2s96c396yncwwgem1j27"
interface = "192.0.2.10"
port = 47808
broadcast = "192.0.2.255"

[device]
id = "dv_01ma8k2sbx85rw88ns21hhyvf4"
instance = 1001
address = "192.0.2.20:47808"

[[points]]
id = "pt_01ma8k2secgb1pka4hg3d217c2"
name = "Supply fan command"
device = "dv_01ma8k2sbx85rw88ns21hhyvf4"
object_type = "binary-output"
object_instance = 1
property = "present-value"
kind = "boolean"
stale_after_seconds = 14

[[points]]
id = "pt_01ma8k2sgt5wakeqxw01c4ttxy"
name = "Supply fan status"
device = "dv_01ma8k2sbx85rw88ns21hhyvf4"
object_type = "binary-input"
object_instance = 1
property = "present-value"
kind = "boolean"
stale_after_seconds = 14

[[points]]
id = "pt_01ma8k2skb8q2sn5z69kv1zdh7"
name = "Supply air temperature setpoint"
device = "dv_01ma8k2sbx85rw88ns21hhyvf4"
object_type = "analog-value"
object_instance = 1
property = "present-value"
kind = "number"
unit = "DEG_C"
scale = "absolute"
range = [10.0, 35.0]
stale_after_seconds = 60

# The fan is commanded on and does not run, or runs without a command.
[rule]
library_id = "AHU-0039"
program_key = "482bacd889ba002194823cd71cc087b134d5fce31424534759a9ea2aebd798a2"
equipment = "eq_01ma8k2src4dh1x3kv20nc5hm0"

[[rule.inputs]]
input = "Start_Stop_Command__Supply_Fan"
point = "pt_01ma8k2secgb1pka4hg3d217c2"

[[rule.inputs]]
input = "Fan_On_Off_Status__Supply_Fan"
point = "pt_01ma8k2sgt5wakeqxw01c4ttxy"

# The node writes nothing until a person has confirmed this table.
[level_table]
confirmed = false

[level_table.priorities]
emergency = 7
operator = 8
demand = 10
agent = 12
request = 13
sequence = 14
schedule = 15

# The points that may be commanded.
[allow_list]
points = ["pt_01ma8k2skb8q2sn5z69kv1zdh7"]

[store]
path = "/var/lib/kelva/node.db"

[api]
address = "127.0.0.1:8080"
commands_per_minute = 30
```

## Every field

A field has a default only where the table names one. Leave out any other and the file is refused. So is
a key that is not in these tables, which also catches a slip in a name. Put no password or other secret
in the file.

A file has at most 128 KiB, and a list at most 256 entries. Names and other texts for people have at most
256 bytes, with at least one letter or digit, and something in them that people can see.

The numbers of a `range` go from -9007199254740991 to 9007199254740991. Some controllers report a limit beyond
that, such as 3.4e38, for a point that has none. Write the lowest and the highest value that the point can really
have.

### `[site]`

You can leave out this table. The site then keeps the time zone that it has in the store, and a new site has UTC.

| Field | Meaning | Limits |
| --- | --- | --- |
| `time_zone` | The time zone of the site. | An IANA name, such as `America/Chicago`, spelled exactly so. Default: the one that the site has, and `Etc/UTC` for a new site |

The node never takes the time zone that the machine is set to. An old name such as `US/Central` is accepted and
stays as you wrote it. These name no place and are refused: `right/...`, `posix/...`, `posixrules`,
`localtime` and `Factory`.

The rules of the time zones come from the operating system or from the copy that is a part of the node. At
each start the node takes the newer one. A copy of the operating system that does not say its release counts
as older, so the node never uses it.

The node takes its own copy for every zone when both are the same release, or when the operating system has no
usable file for the zone of your site. A name that the copy in use does not have is refused, and the check says
which copy that is.

Governments change these rules at short notice. After you update the time zone data of the operating system,
restart the node, because it chooses only at a start. The log then says which copy and which release it uses,
and [why](/configure/keep-the-clock-and-the-time-zone-right/#why-the-node-uses-that-time-zone-data).

### `[network]`

| Field | Meaning | Limits |
| --- | --- | --- |
| `id` | The id of the network. | Prefix `nw` |
| `interface` | The IPv4 address of this machine on the network. | 1.0.0.0 to 223.255.255.255 |
| `port` | The UDP port of the node. BACnet/IP uses 47808. | 1 to 65535 |
| `broadcast` | The IPv4 broadcast address of the network. | 1.0.0.0 to 223.255.255.255, or `255.255.255.255` |

### `[device]`

| Field | Meaning | Limits |
| --- | --- | --- |
| `id` | The id of the device. | Prefix `dv` |
| `instance` | The instance of its BACnet Device object. | 0 to 4194302 |
| `address` | Its IPv4 address and UDP port. | 1.0.0.0 to 223.255.255.255, with a port from 1 to 65535 |

The interface, the broadcast and the device need three different addresses. For a simulated device on the
same machine, all three can be loopback addresses, such as `127.0.0.1`. The device then needs another port
than the node, or another address. Loopback addresses and others do not go together.

The node reads a device on a real network, and writes nothing to it. It writes only to a device whose address is on
loopback, and no setting changes that. A command to any other device is refused with `not_on_loopback`.

[Stop the node](/configure/run-and-stop-the-node/) before you give a device another address, and see that nothing is
left on it. The node cannot release a value on a device that is no longer on loopback. It names each one in the log
when it starts, and releases it once the file has the loopback address again. If the device stays elsewhere, release the
value on the device yourself. The log goes on naming it.

### `[[points]]`

One table for each point. No two points may have the same id, or the same object.

| Field | Meaning | Limits |
| --- | --- | --- |
| `id` | The id of the point. | Prefix `pt` |
| `name` | The name that people see. | A text |
| `device` | The id of the device that has it. | The id in `[device]` |
| `object_type` | The type of the BACnet object. | One from the list below |
| `object_instance` | The instance of the object. | 0 to 4194302 |
| `property` | The property that is read. | `present-value` |
| `kind` | What its values are. | The kind that fits the object type |
| `unit` | The unit of a number. | One from the table of units below, or `none`. Only for `number` |
| `stated_unit` | The unit of a number, in place of `unit`, when you [state it for a device that does not say it](#state-a-unit-that-the-device-does-not-say). | One from the table of units below. Only for `number`, and never beside `unit` |
| `scale` | Whether a temperature is a reading or a difference of two. With a unit that is no temperature, write `absolute`. At a pressure the word does not mean absolute pressure: the node does not tell it from gauge pressure. | `absolute` or `difference`. Only with a unit other than `none` |
| `range` | The lowest and the highest value that can be true. Anything outside counts as bad. | Two rising numbers. For `multistate`, states from 1 to 4294967295. Only for `number` and `multistate` |
| `stale_after_seconds` | How old a value may get, in seconds, before the node stops trusting it. | 13 to 900 |

These object types go with each kind:

| `kind` | `object_type` |
| --- | --- |
| `number` | `analog-input`, `analog-output`, `analog-value` |
| `boolean` | `binary-input`, `binary-output`, `binary-value` |
| `multistate` | `multi-state-input`, `multi-state-output`, `multi-state-value` |
| `text` | `characterstring-value` |

These are the units:

| `unit` | What it is |
| --- | --- |
| `DEG_C` | Degrees Celsius |
| `DEG_F` | Degrees Fahrenheit |
| `K` | Kelvins |
| `PA` | Pascals |
| `KiloPA` | Kilopascals |
| `PSI` | Pounds per square inch |
| `IN_H2O` | Inches of water |
| `M3-PER-SEC` | Cubic metres per second |
| `M3-PER-HR` | Cubic metres per hour |
| `L-PER-SEC` | Litres per second |
| `FT3-PER-MIN` | Cubic feet per minute (cfm) |
| `GAL_US-PER-MIN` | US gallons per minute (gpm) |
| `M-PER-SEC` | Metres per second |
| `FT-PER-MIN` | Feet per minute (fpm) |
| `W` | Watts |
| `KiloW` | Kilowatts |
| `BTU_IT-PER-HR` | British thermal units per hour (Btu/h) |
| `TON_FG` | Tons of refrigeration |
| `KiloW-HR` | Kilowatt-hours |
| `THM_US` | US therms |
| `M3` | Cubic metres |
| `GAL_US` | US gallons |
| `UNITLESS` | A number for which the device says that it has no unit, such as a fraction from 0 to 1 |
| `PERCENT` | Percent, also of relative humidity |
| `PPM` | Parts per million |

Write the unit that the device itself gives for the object. The node does not convert the number, and a point whose
device gives another unit, or none, is bad. If the device gives none, you can
[state the unit](#state-a-unit-that-the-device-does-not-say). If the unit of the device is not in the table, write `none`: the node then
takes every number as it comes. It refuses a command to such a point, unless the device itself says that the object has
no unit.

A device can also give relative humidity for a point in `PERCENT`, or the unit of a difference for a point with the scale
`difference`. The node reads such a point, and refuses a command to it with `device_unit_differs`.

The node reads every point each 5 seconds and waits up to 3 seconds for an answer. Below 13 seconds, one
missed read would make a point stale.

#### State a unit that the device does not say

Some devices say "no units" for an object that has one, or have no property for its unit. You can state the unit for such
a point:

1. Look at the number first, and compare it with the real value at the equipment. A share from 0 to 1 rightly has no unit.
   Stated as percent, 0.47 would read as 0.47 %.
2. Write `stated_unit = "DEG_C"` in place of the line with `unit`. Keep `scale`.
3. Take the statement out once the device names a unit: write `unit` again.

State a unit only where the device says none. The node then uses the number, and the API marks it with
[`unit_stated`](/api/read-points-and-follow-the-stream/#read-a-point). A device that names another unit still makes the
point bad, and so does a read of the unit that fails.

- **A statement can hide a fault.** A device that lost its setup often says "no units" too. A statement that was left on
  the point then hides that.
- **The node writes to no such point.** It refuses a command with `device_unit_differs` until the device names the unit
  itself.
- **The statement holds for the whole entry as it stands,** also after you change its scale, its object or its device.
- **The node does not notice another device** that answers at the address with the same instance. The statement then holds
  for that one too.

### `[rule]`

| Field | Meaning | Limits |
| --- | --- | --- |
| `library_id` | The fault rule that runs. | `AHU-0039` |
| `program_key` | The exact program of that rule. If yours is another one, the check prints the right key. | 64 characters |
| `equipment` | The id of the equipment that the rule watches. | Prefix `eq` |

A file written for Kelva v0.1 has the key of an older program, and the check refuses it. Copy the key that
the check prints into `program_key`, and check the file again.

Each new answer of the rule becomes one entry of the
[journal](/configure/what-the-node-keeps/#what-the-store-keeps-of-each-start-and-stop). The check refuses a
rule whose longest possible entry would not fit there. No rule of the library is that large.

### `[[rule.inputs]]`

One table for each input of the rule. Each input has one point of its own.

| Field | Meaning | Limits |
| --- | --- | --- |
| `input` | The name of the input. | `Start_Stop_Command__Supply_Fan` and `Fan_On_Off_Status__Supply_Fan`, each once |
| `point` | The id of the point that feeds it. | A point of the kind `boolean` |
| `device_fault` | What the rule does while the device reports a fault for the point. `hold` waits, and `pass` uses the value. | `hold` or `pass`. Default: `hold` |
| `device_fault_reason` | Why the value can be used all the same. | A text. Only with `pass`, which needs it |
| `out_of_service` | What the rule does while the object is out of service. `pass` uses the value, and `hold` waits. | `pass` or `hold`. Default: `pass` |

The points of this rule need a `stale_after_seconds` of 13 or 14. The rule reports a fault after 15
seconds. If a value could last as long as that, a fault could rest on one old reading.

### `[level_table]` and `[level_table.priorities]`

| Field | Meaning | Limits |
| --- | --- | --- |
| `confirmed` | Whether a person has confirmed the priorities for this site. | `true` or `false` |
| `confirmed_by` | Who did. | A text. Only with `confirmed = true`, which needs it |
| `confirmed_at` | When. | A date and time with its offset from UTC, without quotation marks. Only with `confirmed = true`, which needs it |
| `emergency`, `operator`, `demand`, `agent`, `request`, `sequence`, `schedule` | The BACnet priority that each level writes at. A lower number is stronger. | 3, 4, or 7 to 15. Each is higher than the one before it |

The node leaves the other priorities alone. 1 and 2 are for life safety, and 5 is for the protection of
equipment. A device uses 6 itself, and a write that names no priority lands at 16.

### `[allow_list]`, `[store]` and `[api]`

| Field | Meaning | Limits |
| --- | --- | --- |
| `points` | The ids of the points that may be commanded. | Each point once, and none on an input object or with the kind `text`. It may be empty |
| `path` | The file in which the node keeps its data. | An absolute path |
| `address` | The IP address and TCP port of the API. | An address of this machine alone, such as `127.0.0.1` or `[::1]`, with a port from 0 to 65535. 0 takes [any free port](#any-free-port) |
| `commands_per_minute` | How many commands the API takes in a minute, from all callers together. A release never counts. | 1 to 600. Default: 30 |

#### Any free port

With port 0, as in `127.0.0.1:0`, the operating system gives the API a free port at each start. That is useful when
another program starts the node, such as a test, or when several nodes run on one machine. No two of them get the same
port. The program reads the address from the line [`the API listens`](/configure/read-the-log/)
in the log.

Write a port of your choice for a node that people use. With port 0 its address changes at each start.
