# The building simulator

Design note for AIO-1137, written by the design lead on 2026-12-23. The owner decided that day to build
the simulator into this repository as a tool that others can use too. It extends
[simulation-bench.md](simulation-bench.md), which holds the plants, the fault scripts and simulated time.
Nothing here is built. The figures under "What was measured" come from a prototype that is not in the
repository.

`kelva-simulator` is one program that puts a whole building on a BACnet/IP network: controllers,
equipment and meters, described in a file and fed from recorded data, from a plant model or from a load
generator. The bench uses it to run the node for days and for simulated years. Anyone who writes a BACnet
client can use it without Kelva.

## Decisions

| Decision | Issue |
| --- | --- |
| One program and one site file. A new type of device is an entry in the file, never new code. | AIO-1138 |
| Recorded data is read from Parquet in the layout of the node's sealed history files, so the archive of any node can be played back as a building. | AIO-1138, AIO-1139 |
| A folder on the disk is the default source. An S3-compatible bucket is an option, and nobody needs a cloud account. | AIO-1140 |
| A replayed point takes a command as a controller does, but nothing else reacts to it. Whatever needs a reaction runs on a modelled device, and the file and every report say which is which. | AIO-1138, AIO-1141 |
| The repository holds no recorded data of others. It holds a list of open data sets with their licences, and the program fetches one on request. | AIO-1140 |
| A simulated year runs in one process on the simulated clock. The packaged node meets the simulator over UDP, in real time only. | AIO-1143 |

## Where it lives

- The crate is `bench/crates/kelva-simulator`, a library and a program. The rule of the bench holds: no
  node crate names it but under `[dev-dependencies]`, and the node's package never contains it.
- It reads history files with the reader of `kelva-history`, not one of its own. A bench crate may use a
  node crate; the other way round is refused by `scripts/check-bench-containment.py`.
- It is for Linux on x86-64 and 64-bit ARM. It is published in the container image of the demo (AIO-973),
  for both, and builds from source with cargo. It gets no Debian package and no row in the release manifest.
- It builds on the devices of the scale bench (AIO-395) and the plant devices of AIO-495, and replaces
  neither: they become its sources `load` and `plant`.

## The site file

The site file is JSON under the rules of
[data-and-service-patterns.md](data-and-service-patterns.md), "File formats", at revision 1, with a JSON
Schema in the repository, because a person edits it by hand. It has these parts:

| Part | Holds |
| --- | --- |
| `types` | Each type of device once: its vendor and model texts, and its objects with type, instance, name, units, description, whether it can be commanded, and COV increment |
| `devices` | Each device: instance number, address, its type, and its source |
| `sources` | Named sources: `replay` with a folder or bucket and its time settings, `plant` with a plant, a seed and a fault script, or `load` with the scale bench's file of change rates and a seed |
| `network` | The address to bind, the port, and whether devices have an address each or a port each |

A replayed device says how the series of its objects are named, with a pattern such as
`ahu-1/{object}`, and may name the series of one object by itself. So a building with 50 like VAV boxes
needs one type and 50 short entries.

Bounds: 4 MiB, 2,000 devices, 500 types, 5,000 objects in a type, 100,000 objects in all and 8 levels.
A file over a bound, two devices with one instance or one address, an object with no series, and a series
whose value type does not fit its object are refused at the start, each with the entry that is wrong.
`kelva-simulator check` finds them all in one run and starts nothing.

## Replayed points

**Files.** The sealed files and catalog files of [histories.md](histories.md), "Sealed files". The
simulator checks the format revision and refuses one it does not know. It reads by row group and keeps at
most two for each open file in memory. A file is not trusted: bounds and typed errors are the reader's, as
in the node.

**Time.** The recording is moved by a whole number of weeks, so that a Monday morning is played on a
Monday morning. The program chooses the smallest move that puts the present inside the recording, or takes
`shift_weeks` from the file, where 52 keeps the season too. At the end the recording starts again from the
first full week, and the log says so. The move is counted in UTC, so in a zone with summer time a
recording can be an hour off for part of the year.

**Gaps.** A real device does not know that its recording has a gap. A sample that the recording marks as
bad, and a stretch without a sample longer than twice the series' heartbeat, are served with the last
value, the fault flag set and a reliability other than "no fault detected". `gaps: "hold"` in the source
serves the last value without the flag, for a recording that holds changes only.

**Commands.**

| Point | What a write does |
| --- | --- |
| Not commandable | Refused with write access denied |
| Commandable | The recording is written at priority 16, as the controller's own logic would write. A write at a higher priority wins and stays, through later samples, until it is relinquished. The point then shows the recorded value again |
| Commandable, a write at priority 16 | Taken, and replaced by the next recorded sample, as a controller's own logic would replace it |

Nothing else in the recording reacts. A replayed zone does not get warmer because its valve was opened.
So a test of a control loop, a sequence or the effect of a command that runs on a replayed device proves
nothing, and the scenario runner refuses it. The command path itself, meaning the write, the read-back, the
priority array and the release, can be tested on one.

## Modelled devices

A device of the source `plant` is a controller of the gate plant (AIO-495), served with its true values
kept beside the served ones, and a write moves the plant. Recorded and modelled devices can stand in one
site: recorded meters and air handlers beside a plant that answers commands.

The gate plant has three types of day. A year needs weather (AIO-1142). The plant gets a weather file: hourly outdoor
temperature, humidity and sun, in the same Parquet layout, with an occupancy schedule and holidays. Between
two hours it is interpolated linearly. The weather that the repository holds is made by a seeded generator,
and a file of a real place is fetched like any other data set. The three types of day stay for the pull
request gate.

## Network

- **An address each** is the default on Linux: every device has an address of its own at UDP port 47808, as
  on a site, and one broadcast finds them all. On the loopback network this needs no setup. On another
  interface the addresses must exist already; the simulator never changes the network of its host.
- **A port each** on one address is for hosts whose loopback network has a single address. Discovery by
  broadcast does not work there, and the start output says so.
- It binds to loopback unless the file names another address and the command has `--on-network`. The start
  output then says that the devices are visible to every BACnet client there. It answers and never starts a
  conversation: no Who-Is, no unasked I-Am, no write to anybody. It must not run on the network of a real
  building, and its guide page says so first.
- Devices behind a BACnet router come when Kelva's driver can read one.

## Converting data

`kelva-simulator convert` reads CSV files, wide or long, and a mapping file in JSON that names for each
column the series, value type, unit and time zone, and writes sealed files, catalog files and a site file
to begin with. A column that nobody mapped, a value that is not a number and a time that goes backwards are
counted and reported by column, never guessed. Like the import in [histories.md](histories.md), it writes
to a new folder and changes no source file. It never opens a format that can run code when it is read, such
as a Python pickle.

## Data sets

The list is `bench/data-sets.json`. An entry has a name, the publisher, the page, the address of each file
with its size and SHA-256, the licence with its SPDX name, the credit line, the mapping file and whether
the data are recorded or simulated. An entry without a licence that allows use and sharing is not accepted.

`kelva-simulator fetch <name>` shows the licence and the size, downloads into a folder, checks each digest
and converts. The credit line goes into the site file, and the start output prints it. The archive reader
refuses a path outside the folder, a link, and more than the stated size.

Read on 2026-12-23:

| Data set | What it has | Licence |
| --- | --- | --- |
| [LBNL fault detection data sets](https://faultdetection.lbl.gov/data) | Simulated air handlers, terminal boxes and plants, a year at one minute, with labelled faults | CC BY 4.0 |
| [Purdue building operational data](https://github.com/cai40-purdue/purdue-building-operational-dataset) | Two real buildings at 15 minutes, 378 points for 35 days and 201 points for a month, with Brick models | CC BY 4.0 |
| [Building 59, Berkeley](https://zenodo.org/records/5951008) | A real office, three years, 337 series | CC0 |
| [Hospital air handlers](https://zenodo.org/records/23401404) | Five real air handlers | CC BY 4.0 |

In the first set, the four files of different coil leakage for the single duct air handler are the same
bytes, and so are the four of different outdoor air bias. A run must not count them as levels of a fault.
Data of a site that somebody gave to the project are never listed and never in the repository without that
person's written yes.

## A simulated year

One process holds the node's parts, the devices on the in-memory segment and the simulated clock, in
lockstep as in [simulation-bench.md](simulation-bench.md), "Time". The run goes through midnight seals,
month ends, both changes of the clock, a leap day in one of its years, holidays, seasons and a year of
retention rules. It checks that:

- every value the devices served is in the history or in a counted gap;
- every schedule change came at its local time, also on the two days when the clock changes;
- no record, file or table grows without the bound that its note gives;
- a restart at a random step, chosen by the seed, continues as the notes say;
- two runs with one seed end with the same digests.

It runs nightly for one month and by hand for a year, never in the pull request gate. It proves nothing
about real time: no real timers, no network faults, no slow disk. Those need the packaged node and the
simulator over UDP for days ([performance-budget.md](performance-budget.md)).

## What was measured

A prototype on rusty-bacnet at the pinned commit, on 2026-12-23, on a container with 4 cores of x86-64,
release build, one run each. ARM was not measured.

| What | Result |
| --- | --- |
| 100 devices of 50 points in one process, an address each | Ready in 88 ms, 44 MB resident |
| 1,000 value changes and 1,000 value reads a second | 6.2 % of one core, about 24 times the edge design load |
| Reads of 25 points a request | 35,000 values, no failed request |
| One broadcast Who-Is | All 100 devices answered |
| A write at priority 8 on a replayed point | Won, stayed while the replay went on, and gave way to the recording when it was relinquished |
| BACnet alone on simulated time, 216 points read once a simulated minute | About 76,000 times real time |
| The same with 5,000 points | About 3,000 times real time |

The last two rows had no node in them: no history, no engine frames, no store. How fast a whole node runs
through a year is not known, and is measured with the first run that has history.

Not tried: reading from a bucket, change of value from replayed points at scale, and 2,000 devices.

## Left out

- Other protocols. Modbus and Haystack devices may become sources of the same site file when their drivers
  exist.
- A speed other than real time over UDP. Device clocks would run away from the node's.
- Anything that copies the habits of one maker's controllers. The scripted quirks are AIO-215.
- A hosted demo.
