# The building simulator

Design note for AIO-1137, written by the design lead on 2026-12-23. The owner decided that day to build
the simulator into this repository as a tool that others can use too, and earlier the same day chose
simulated runs as the gate of v0.12. The decisions in the table below are the design lead's. It extends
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
| One program and one site file. A new type of device is an entry in the file, never new code. It comes with v0.5.1, since the run of the installed node after v0.5.2 needs a building beside it (AIO-1163). | AIO-1138 |
| Recorded data is read from Parquet in the layout of the node's sealed history files, so the archive of any node can be played back as a building. | AIO-1138, AIO-1139 |
| A folder on the disk is the default source. An S3-compatible bucket is an option, and nobody needs a cloud account. | AIO-1140 |
| A replayed point takes a command as a controller does, but nothing else reacts to it. Whatever needs a reaction runs on a modelled device, and the file and every report say which is which. | AIO-1138, AIO-1141 |
| The repository holds no recorded histories of others. (Redacted captures of single exchanges, for the drivers' tests, are another matter: [haxall-bench.md](haxall-bench.md), [driver-model.md](driver-model.md).) It holds a list of open data sets with their licences, and the program fetches one on request. | AIO-1140 |
| A simulated year runs in one process on the simulated clock. The packaged node meets the simulator over UDP, in real time only. | AIO-1143 |

## Where it lives

- The crate is `bench/crates/kelva-simulator`, a library and a program. The rule of the bench holds: a node
  crate names it under `[dev-dependencies]` or not at all, and the node's package never contains it.
- It reads history files with the reader of `kelva-history`, not one of its own. A bench crate may use a
  node crate; the other way round is refused by `scripts/check-bench-containment.py`. So of the node
  crates only `kelva-node` names the simulator in its tests: a lower crate that did would build a part of
  the node twice, once for itself and once under the simulator. No script sees that, the reviewer does.
- It is for Linux on x86-64 and 64-bit ARM. It is published in the container image of the demo (AIO-973),
  for both, and builds from source with cargo. It gets no Debian package and no row in the release manifest.
- It builds on the devices of the scale bench (AIO-395) and the plant devices of AIO-495, and replaces
  neither: they become its sources `load` and `plant`.

## The site file

The site file is JSON under the rules of
[data-and-service-patterns.md](data-and-service-patterns.md), "File formats", at revision 1, with a JSON
Schema in the repository, because a person edits it by hand. It is a file of the bench: it is outside the
node's layout number, and it may change in place until 1.0. It has these parts:

| Part | Holds |
| --- | --- |
| `types` | Each type of device once: its vendor and model texts, and its objects with type, instance, name, units, description, COV increment, `initial` value, and how it takes a write: `none`, `priority` (a priority array) or `plain` (a value without one) |
| `devices` | Each device: name, instance number, address, its type, and its source |
| `sources` | Named sources: `replay` with a folder or bucket and its time settings, `plant` with a plant, a seed and a fault script, or `load` with the scale bench's file of change rates and a seed |
| `network` | The address to bind, the port, and whether devices have an address each or a port each |

A replayed device says how the series of its objects are named, with a pattern such as
`ahu-1/{object}`, and may name the series of one object by itself. So a building with 50 like VAV boxes
needs one type and 50 short entries. `{object}` is the object's name in its type and `{device}` the
device's name; everything else in a pattern stands for itself, and the result must equal a series name in
the recording. Two objects of one type with one name are refused. Two objects that play one series are
allowed. A recording in which two files hold the same series for the same time is refused, unless one is a
late file, which is merged as the history reader does it.

Bounds: 4 MiB, 2,000 devices, 500 types, 5,000 objects in a type, 100,000 objects in all and 8 levels.
A file over a bound, two devices with one instance, name or address, an object with no series, and a series
whose value type does not fit its object are refused at the start, each with the entry that is wrong.
`kelva-simulator check` finds them all in one run and starts nothing.

The scale bench's file of change rates, which `load` reads, has bounds of its own: 64 KiB, 32 classes of
points, 500 points for a device, 1 KiB for a `note` and 3 levels. A class of analog inputs or accumulators
may name its `units`, by the protocol's name as in `types`, and has "no units" without it (AIO-395).

**While it runs**, `kelva-simulator device <name> silent` takes a device off the network and `back` returns
it, over a local socket. The socket exists only with `--control <path>`, has mode 0600, and takes one short
line per request; a longer or unknown one is refused. The scenario runner uses it for lost devices. There is
no control over the network.

## Replayed points

**Files.** The sealed files and catalog files of [histories.md](histories.md), "Sealed files". The
simulator checks the format revision and the columns, and refuses what it does not know. A file is not
trusted: bounds and typed errors are the reader's, as in the node.

**Memory.** Rows are sorted by series and then by time, so one hour of a building is spread over the whole
file. The simulator therefore does not play from the open file. Before each day of the recording it reads
through the files that hold that day, one row group at a time, and keeps the day's samples of every series
it serves in a compressed copy in memory. It holds two days at most, in at most 512 MB, a bound that the
command can change. `check` reads the counts and refuses a recording whose fullest two days do not fit,
with the figure it would need.

**Time.** The program plays whole weeks only: from the first Monday 00:00 UTC in the recording to the last
one. What lies before and after is not played, and a recording without one full week is refused. The weeks
are moved by a whole number of weeks, so that a Monday morning is played on a Monday morning. The program
chooses the smallest move that puts the present inside them, or takes `shift_weeks` from the file, where 52
keeps the season too. At the end it starts again from the first of these weeks, and the log says so. The
move is counted in UTC, so in a zone with summer time a recording can be an hour off for part of the year.

**What a recorded state becomes.** A real device does not know that its recording has a gap.

| In the recording | Served |
| --- | --- |
| Good | The value, with no fault detected |
| Stale, down, or no sample for longer than the source's `gap_after` | The last value, the fault flag, and the reliability "communication failure" |
| Bad | The last good value, the fault flag, and the reliability that names the cause where BACnet has one, otherwise "unreliable, other" |
| Disabled, never read, or a time before the first sample | The type's `initial` value, or zero, inactive or the first state, with the fault flag and "communication failure" |
| The flags in alarm, fault, overridden and out of service | The same flags. An object that is out of service still takes a write only as its type says |

Neither the sealed files nor the catalog say what heartbeat a series was recorded with, so `gap_after` is a
setting of the source, 30 minutes by default, twice the recorder's default, and may be set for one series.
`gaps: "hold"` serves the last value of a gap without the flag, for a recording that holds changes only.
It does not hide a state that the recording marks.

**Commands.**

| Case | What happens |
| --- | --- |
| A point of the kind `none`, or any property other than the present value | Refused with write access denied |
| `priority` | The recording is written at priority 16, as the controller's own logic would write. A write at a higher priority wins and stays, through later samples, until it is relinquished. The point then shows the recorded value again |
| `priority`, a write or a relinquish at 16 | Taken, and replaced by the next recorded sample, as a controller's own logic would replace it |
| Every slot empty | The relinquish default. Each recorded sample sets it too, so it is the last recorded value |
| A gap while a higher write holds | The commanded value stays without the fault flag, because the recording is not what is served. When it is relinquished and the gap goes on, the flag is set |
| `plain` | A write replaces the value until the next recorded sample. This is for testing the array that the node keeps for such a point |
| Minimum on and off times | Not there: a replayed object has no such property and never delays a write |
| The simulator starts again | The arrays are empty and the recording stands. So the machine of the simulator is not restarted in a scenario about a node that stops |

Nothing else in the recording reacts. A replayed zone does not get warmer because its valve was opened.
So a test of a control loop, a sequence or the effect of a command that runs on a replayed device proves
nothing, and the scenario runner refuses it. The command path itself, meaning the write, the read-back, the
priority array and the release, can be tested on one.

## Modelled devices

A device of the source `plant` is a controller of the gate plant (AIO-495), served with its true values
kept beside the served ones, and a write moves the plant. Recorded and modelled devices can stand in one
site: recorded meters and air handlers beside a plant that answers commands.

One gate plant is one air handler and five boxes. A larger site runs several, each with a seed of its own:
38 of them give the 190 terminal units of the edge design load, with 38 air handlers of which ten are
commanded.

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
  output then says that the devices are visible to every BACnet client there. It must not run on the network
  of a real building, and its guide page says so first.
- **It answers and never starts a conversation:** no Who-Is, no unasked I-Am, no write to anybody. The one
  exception is a notification to a client that subscribed. A device holds at most 64 subscriptions and the
  program 40,000, a subscription without an end counts like any other, and one over the bound is refused.
- **One forged broadcast must not make a flood.** All devices together send at most 500 I-Am a second, and
  a device whose answer is still waiting does not queue a second one.
- The description of every device begins with "Simulated", so that a person who finds one on a network
  knows what it is.
- Devices behind a BACnet router come when Kelva's driver can read one.

## Converting data

`kelva-simulator convert` reads CSV files, wide or long, and a mapping file in JSON that names for each
column the series, value type, unit and time zone, and writes sealed files, catalog files and a site file
to begin with. A column that nobody mapped, a value that is not a number and a time that goes backwards are
counted and reported by column, never guessed. Like the import in [histories.md](histories.md), it writes
to a new folder and changes no source file. It never opens a format that can run code when it is read, such
as a Python pickle, and it reads no spreadsheet file: a person saves one as CSV first.

Bounds: a mapping file of 4 MiB, 10,000 columns and 1 MiB a line. A longer CSV file takes time and not
memory.

## Data sets

The list is `bench/data-sets.json`. An entry has a name, the publisher, the page, the address of each file
with the size of the download, its SHA-256, and for an archive the number of its entries and its unpacked
size; the licence with its SPDX name, its address and the page that states it; the credit line, the mapping
file, and whether the data are recorded or simulated. An entry without a licence that allows use and
sharing is not accepted.

`kelva-simulator fetch <name>` shows the licence and the size, downloads into a folder, checks each digest
and converts. It follows at most five redirects, to HTTPS only, and the digest decides whatever address
answered in the end. A download over its stated size is cut off. The archive reader refuses a path outside
the folder, a link, more entries and more bytes than stated. Beside the converted files it writes
`CREDITS.txt` with the credit line, the licence and its address, and what the conversion changed, which
CC BY 4.0 asks for. The credit line goes into the site file too, and the start output prints it.

The credentials of a bucket come from the environment. A site file with one is refused, and none is ever
printed, logged or put in an error text.

Read on 2026-12-23:

| Data set | What it has | Licence |
| --- | --- | --- |
| [LBNL fault detection data sets](https://faultdetection.lbl.gov/data) | Simulated air handlers, terminal boxes and plants, a year at one minute, with labelled faults | CC BY 4.0, as the entry in the [government's data catalogue](https://catalog.data.gov/dataset/lbnl-fault-detection-and-diagnostics-datasets) for DOI 10.25984/1881324 states. The set's own page names none |
| [Purdue building operational data](https://github.com/cai40-purdue/purdue-building-operational-dataset) | Two real buildings at 15 minutes, 378 points for 35 days and 201 points for a month, with Brick models | CC BY 4.0 |
| [Building 59, Berkeley](https://zenodo.org/records/5951008) | A real office, three years, 337 series | CC0 |
| [Hospital air handlers](https://zenodo.org/records/23401404) | Five real air handlers, published as spreadsheets: not fetched by name until somebody publishes them as CSV, and usable by hand | CC BY 4.0 |

In the first set, the four files of different coil leakage for the single duct air handler are the same
bytes, and so are the four of different outdoor air bias. A run must not count them as levels of a fault.
Data of a site that somebody gave to the project are never listed without that person's written yes, and
their histories are never in the repository.

## A simulated year

One process holds the node's parts, the devices on the in-memory segment and the simulated clock, in
lockstep as in [simulation-bench.md](simulation-bench.md), "Time".

**The run.** It starts on 1 January 2028 in a zone with summer time and ends on 31 January 2029. That holds
a leap day, both changes of the clock, every season, a year's end, and the first run of a rule that keeps
raw samples for one year. The site has 500 points: two gate plants with the weather year (AIO-1142) and
generated devices. Every library rule and, from v0.10, every sequence that fits the plants runs, and so do
their schedules with holidays. A month at the edge design load is run beside it, and says how large a year
at that load would be.

| Check | Due from |
| --- | --- |
| Every sample the node took is in the history as its recording policy says, or in a counted gap | v0.8.1 |
| Every schedule change came at its local time, also on the two days when the clock changes | v0.8.1 |
| No record, file or table grows without the bound that its note gives | v0.8.1 |
| A restart at a random step, chosen by the seed, continues as the notes say | v0.8.1 |
| Two runs of one month with one seed end with the same digests | v0.8.1 |
| Every sequence frame ran, or the journal says why not | v0.10 |
| Compaction keeps every sample, and a retention rule removes what its preview listed and nothing else | v0.12 |

Each check reports how much it looked at, and one that looked at nothing fails.

**The digests** cover the history's samples in order of series and time, the events, the journal's entries
and the last value of every object. Equal digests need equal identifiers, and today the node takes the
random part of an identifier, and the name of the machine's start that every journal entry holds, from the
system. AIO-1143 therefore hands both in, as the clock is handed in: a test build may give ones that follow
the seed, a release build has only the system's. The seeded source sits behind a feature of its own, which
joins the test-only features in `scripts/check-crate-graph.py`, and the check of the shipped build (AIO-361)
looks for it too. Keys and secrets never come from it.

The year runs a test build of the commit it is about, with the simulated clock and the seeded source. That
build is never packaged, signed or published. A month runs nightly and a year by hand, never in the pull
request gate. Before v0.12 is tagged the year passes on the commit of the first candidate and again on the
commit of each later one, unless the owner accepts less for that fix
([performance-budget.md](performance-budget.md), "The run of the first release").

A simulated year proves nothing about real time: no real timers, no network faults, no slow disk. Those need
the packaged node and the simulator over UDP for days.

## What was measured

A prototype on rusty-bacnet at the pinned commit, on 2026-12-23, on a container with 4 cores of x86-64,
release build, one run each. ARM was not measured.

| What | Result |
| --- | --- |
| 100 devices of 50 points in one process, an address each | Ready in 88 ms, 44 MB resident |
| 1,000 value changes and 1,000 value reads a second | 6.2 % of one core. That is about 24 times the mean of the edge design load, and equal to its burst |
| Reads of 25 points a request | 35,000 values, no failed request |
| One broadcast Who-Is | All 100 devices answered |
| A write at priority 8 on a replayed point | Won, stayed while the replay went on, and gave way to the recording when it was relinquished |
| BACnet alone on simulated time, 216 points read once a simulated minute | About 76,000 times real time |
| The same with 5,000 points | About 3,000 times real time |

The last two rows had no node in them: no history, no engine frames, no store. How fast a whole node runs
through a year is not known, and is measured with the first run that has history.

Not tried: reading from a bucket, change of value from replayed points at scale, 2,000 devices, playing
from real sealed files, and the bounds above, which are proposals.

## Left out

- Other protocols. Modbus and Haystack devices may become sources of the same site file when their drivers
  exist.
- A speed other than real time over UDP. Device clocks would run away from the node's.
- Anything that copies the habits of one maker's controllers. The scripted quirks are AIO-215.
- A hosted demo.
