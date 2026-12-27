# Kelva performance budget per hardware class (AIO-393)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-393). This file is now the source: amend it by pull request.

Design note, no code, accepted by the owner on 19 December 2026. It sets what a Kelva site node must carry on three classes of hardware, and what the simulation bench must prove before each milestone tag. Every figure is a budget or an estimate, not a measurement, unless the table says measured.

**Since acceptance.** The runtime host note now holds the snapshot rule in its final form, after the later note on engine time and outages: fault rules go to flash only at an orderly stop and never to memory; active sequences use the memory tier and the budgeted flash cadence, and shadows go to memory when a hold lasts as long as the command lease ([runtime-host.md](runtime-host.md), “What the host stores”). A sequence’s stored snapshots are compressed with zstd at level 3 (from AIO-465); a fault rule’s are stored as they are (AIO-684). The 213-block controller the engine measured is a cooling-only terminal unit, not an air handler; the engine line, the snapshot line and finding 1 are corrected for it below. The hot store change in finding 2 is now in [histories.md](histories.md), and what it keeps in memory is counted in the history line. On 22 December the storage pass (AIO-1041) measured the hot store and changed finding 2, the history memory line and the sealed size. On the same day the owner chose the edge hardware (AIO-21): a box with 8 GB of memory and 64 GB of storage is the target and the floor (“The three hardware classes” names it), and an arm64 cloud virtual machine stands in for it for now. That raised the edge memory floor from 4 GB to 8 GB; the budgets did not move. The industrial PC is not chosen yet (AIO-21). On 23 December the owner took the pilot out of the plan and let v0.12 ship on virtual machine runs, with the tests that need a board named as open (AIO-1137). The milestones were renamed on 20 December; the tables use the current names.

## The three hardware classes

Kelva sets one budget per class, not per product, so an integrator can pick any box that meets the class floor. Each class has a floor (the smallest box we design for and support) and a reference box, which the bench measures on. The edge reference box is chosen (owner, 22 December 2026, AIO-21); the industrial PC is still a candidate, not chosen yet: that happens when a site of its class is planned, or before 1.0 at the latest (AIO-21). Until then its rows are run on a larger x86-64 VM, and the rows that only its hardware shows have no run. The products are in Sources.

|  | Edge | Industrial PC | Server |
| --- | --- | --- | --- |
| Reference box | A Compute Module 5 with 8 GB and 64 GB of eMMC, on a carrier (the base target); or an 8 GB Raspberry Pi 5 with an SSD, or an equal or better 64-bit Arm box | Candidate, not chosen yet (AIO-21): a fanless x86-64 industrial PC | A virtual machine or a small rack server, x86-64 or arm64 |
| Processor | 4 64-bit Arm cores at 2.4 GHz | 4 x86-64 cores, up to 3.6 GHz, 6 W | 8 vCPU |
| Memory: floor / reference | 8 GB / 8 GB | 8 GB / 16 GB | 16 GB / 32 GB |
| Storage: floor / reference | 64 GB eMMC, or an SSD of at least 64 GB that holds the node's data / 64 GB eMMC | 256 GB industrial NVMe / 512 GB | 512 GB / 1 TB data-centre SSD |
| Kind of flash | TLC eMMC, 1,000 to 3,000 erase cycles | TLC NVMe with a rated write volume | Data-centre SSD |
| Key store | None on either board, so the data key is in a key file; TPM 2.0 where a carrier adds one | TPM 2.0 | vTPM or none (key file) |
| Temperature | −20 to 85 °C for the bare compute module; the enclosure decides for the box (one 24 V DIN-rail carrier: −25 to 60 °C) | 0 to 50 °C (the candidate); −40 to 70 °C models exist | Machine room |

The edge class is the one that binds. Every budget below is set so that an 8 GB box with 64 GB of storage runs the edge design load with room, and the industrial PC and server carry more of the same software, never different software.

**4 GB may work and is not a design target** (owner, 22 December). What follows from that is the design lead's reading. The node's own budgets were set when the floor was 4 GB and stay as they were, so a 4 GB box should still hold the edge design load without the assistant. No budget run has to prove it, no choice in a note is made for it, and the capacity statement of a release does not name it. The boundary runs record whether it holds.

**Which part.** The base target is part CM5108064: 8 GB, 64 GB of eMMC, wireless (owner, 22 December); CM5008064 is the same module without wireless. The 8 GB parts with 32 GB of eMMC, CM5008032 and CM5108032, are under the storage floor: they last half as long at the same daily writes (“Assumptions on top”). A Raspberry Pi 5 has no eMMC and needs an SSD. A module with less eMMC meets the floor too, if the node's data is on an SSD of at least 64 GB.

For scale, the current field controller of the studied BMS (see [bms-coexistence.md](bms-coexistence.md)) is a 4-core 64-bit Arm processor at 1.6 GHz with 2 GB of memory and 8 GB of eMMC. Its largest licence is 200 devices and 10,000 points (data sheets in Sources). The edge class has faster cores and four times the memory, so parity with that controller is a fair long-run aim for it. It is not the first-release aim, for the reasons in the findings section.

32-bit Arm and a single-board computer booted from a microSD card are not supported classes. The runtime note already excludes 32-bit Arm, and an SD card fails the storage write budget.

## Design load per class

The design load is what a class must carry for 30 days with every budget below met. The edge class carries a mid-size site (a school or office), the industrial PC a large building or small campus, and the server one large campus. The point counts match the small, mid and large sites of the histories note, with one size added at the top.

| Load | Edge | Industrial PC | Server |
| --- | --: | --: | --: |
| Enabled points | 5,000 | 25,000 | 100,000 |
| Field devices | 100 | 500 | 2,000 |
| Field networks (BACnet/IP, Haystack, Modbus) | 4 | 16 | 32 |
| COV subscriptions (16 a device, a guess from the driver note) | 1,600 | 8,000 | 32,000 |
| Fault-rule instances, frame 60 to 300 s | 2,000 | 10,000 | 40,000 |
| Active sequences, frame 1 to 60 s | 200 | 1,000 | 4,000 |
| of which air handlers (several programs each) | 10 | 50 | 200 |
| of which terminal units (the measured 213-block Guideline 36 controller) | 190 | 950 | 3,800 |
| Shadow instances at once | 40 | 200 | 800 |
| Distinct program revisions loaded | 300 | 600 | 1,000 |
| History: series recorded | 5,000 | 25,000 | 100,000 |
| History: samples a day, on average | 3.6 million (one a point every 2 min, about 42 a second) | 36 million (one a minute, about 417 a second) | 144 million (one a minute, about 1,667 a second) |
| History: burst for 10 s | 1,000/s | 5,000/s | 20,000/s |
| Timed fast capture (commissioning) | 50 points at 1 s | 200 points at 1 s | 500 points at 1 s |
| Workspace sessions at once | 10 | 25 | 50 |
| Agent sessions at once | 2 | 5 | 10 |

The samples a day are what the recorder writes. Devices have to change more often than that, because a reader that polls misses a change between two reads, a meter is recorded every 15 minutes, and a point that stands still is written once a heartbeat ([histories.md](histories.md)). So a run at a design load reads the figure from the recorder's own count and chooses its file of change rates to reach it (design lead, 2026-12-24, AIO-395, AIO-400).

The engine is not what limits these counts. The limits are memory, flash writes, startup time and, outside the node, the field networks: a BACnet MS/TP trunk behind a router answers a few requests a second, so 100 devices on MS/TP take minutes to read in full whatever box the node runs on.

## Budgets per class

At its design load, a node on each class stays inside these limits for 30 days. A limit is a test the bench runs, and the node checks the same limits itself: memory, scan time and daily flash writes are admission checks. A deployment that would cross one is refused with the numbers shown, as the runtime note already does for scan time and memory.

The Basis column says where a figure comes from: **chosen** is a target set by this note or the note it names; **derived** is arithmetic on figures named in this note; **engine** is the engine’s own tolerance. First checked names the milestone and issue of the first bench run, or of the test or measurement before it, that holds the row (“What the bench must prove at each milestone”).

| Budget | Edge | Industrial PC | Server | Basis | First checked |
| --- | --: | --: | --: | --- | --- |
| Node memory, steady (resident) | 1 GB | 4 GB | 12 GB | Derived: the edge sum below, with room | v0.6 Command (AIO-400) |
| Node memory, peak | 1.75 GB | 6 GB | 16 GB | Derived: steady plus the peak extras below | v0.6 Command (AIO-400) |
| Assistant memory, resident, when installed ([assistant-process.md](assistant-process.md)) | 512 MiB | 512 MiB | 512 MiB | Chosen: the unit's default ceiling, and on the edge class its highest; a model on the box is refused on the edge class | v0.11 Agents (AIO-779) |
| Scan threads, all together | 0.5 core | 0.5 core | 1 core | Chosen, and a box setting ([runtime-host.md](runtime-host.md), “Processor budget”) | v0.10 Sequences |
| Whole node, mean over a day | 25 % of all cores | 25 % | 25 % | Chosen | v0.6 Command (AIO-400) |
| Whole node, worst minute (daily seal aside) | 60 % | 60 % | 60 % | Chosen | v0.6 Command (AIO-400) |
| Daily seal of history | 10 min of one core | 10 min | 15 min | Chosen | v0.6 Command (AIO-400) |
| Logical writes to storage a day | 1 GB (64 GB eMMC or SSD) | 10 GB | 50 GB | Derived: flash endurance (“Assumptions on top”). Fetching history back from the archive target is counted by itself, with a limit for the year ([histories.md](histories.md), “Reading what only the archive holds”) | v0.6 Command (AIO-400) |
| Disk for node versions, store and journal | 4 GB | 8 GB | 16 GB | Chosen | v0.12 First release |
| Disk for the log store, beside the row above | 1 GB | 5 GB | 20 GB | Chosen: the log store's default size limit ([logging.md](logging.md)) | v0.3.1 Model (AIO-799) |
| Disk for the file store, beside the rows above | 2 GB | 10 GB | 50 GB | Chosen: the file store's default size limit ([file-store.md](file-store.md)) | v0.7.1 Commission (AIO-979) |
| Sealed history a year | 7 to 9 GB | 74 to 85 GB | 300 to 350 GB | Derived ([histories.md](histories.md), “Expected size”) | v0.6 Command (AIO-400), extrapolated from one whole sealed day (AIO-123 measures at v0.5) |
| Power on to node process started | 30 s | 20 s | not set | Chosen | On the edge reference box once the bench has it; holds no tag (AIO-200) |
| Process start to API answering | 10 s | 5 s | 5 s | Chosen | v0.6 Command (AIO-400) |
| Process start to every instance built | 30 s | 30 s | 60 s | Chosen | v0.6 Command (AIO-400) |
| Process start to active sequences running (IP field networks) | 90 s | 90 s | 120 s | Chosen | v0.10 Sequences |
| Update across an engine pin, requalification included (not counting the agent drain of up to 60 min, the 15-minute health window or the orderly shutdown) | 15 min | 10 min | 10 min | Chosen | v0.10 Sequences |
| Orderly shutdown, automation claims released | 5 min | 10 min | 15 min | Derived: 250 claims took about 2 minutes on the v0.1 node (build lead, 20 December), with releases paced ([command-authority.md](command-authority.md), “Budgets” and “What happens when things fail”) | v0.8.1 Operate (AIO-401) |
| Frame start lateness, 99th percentile | 5 % of the period | 5 % | 5 % | Chosen, well inside the engine row below | v0.10 Sequences |
| Frame start lateness, never above | 25 % of the period | 25 % | 25 % | Engine: frame continuity tolerance | v0.10 Sequences |
| Accepted frame to write handed to the driver, 99th percentile | 250 ms | 250 ms | 250 ms | Chosen | v0.10 Sequences |
| A person’s command to device write sent, 95th percentile | 1 s | 1 s | 1 s | Chosen | v0.8.1 Operate (AIO-401) |
| Stop switch to every automation output withheld | 1 s | 1 s | 1 s | Chosen | v0.8.1 Operate (AIO-401) |
| Sample to alarm on the event stream, 95th percentile | 2 s | 2 s | 2 s | Chosen | v0.8.1 Operate (AIO-401) |
| One transaction's hold of the node store's write lock, target | 50 ms | 50 ms | 50 ms | Chosen ([data-and-service-patterns.md](data-and-service-patterns.md), “One writer per crate, short transactions”) | v0.3 Collect for a publish (AIO-1314). The one turn of a checkpoint on a long log is not in it and has a value of its own (AIO-1095); v0.6 Command (AIO-400), which adds one publish and one rename to its load; on the edge reference box once the bench has it, which holds no tag (AIO-200) |
| Point read in the workspace, 95th percentile | 100 ms | 50 ms | 50 ms | Chosen | v0.6 Command (AIO-400) |
| One year of one point as a chart | 2 s | 1 s | 1 s | Chosen | v0.6 Command (AIO-400), on generated history |
| 24 hours raw of 10 series | 1 s | 0.5 s | 0.5 s | Chosen | v0.6 Command (AIO-400) |
| No thermal throttling at enclosure air of | 50 °C | 45 °C | not set | Chosen | On the edge reference box once the bench has it; holds no tag (AIO-200) |

The never-above lateness of a quarter period is the engine’s frame continuity tolerance (engine PR #1256), so a frame later than that is reported as not continuous. The 5 % figure keeps the node far from that edge.

**The orderly shutdown row** covers a planned shutdown, where automation claims are released, paced, before the process exits. Releases are paced per field network, so the time follows the number of claims on the busiest network, and at a device that answers slowly it follows the device. The v0.1 figure fits a device that answers at once. One release takes four requests, or 14 at a device that reads one property at a time, and the regular reads go on in between. In a trial of the driver at its default of 10 requests a second (design lead, 2026-12-26) it took 0.41 s at a device that answers at once, 1.3 s at one that needs 0.3 s for an answer, 1.7 s at one that reads one property at a time, and 7.2 s at one that does both. So 250 claims on one device can take from 2 minutes to half an hour, and a stop gives its releases 3 minutes today; AIO-1281 (v0.6) shortens that and settles the limit. The figures of the row are first estimates scaled from the v0.1 measurement (250 claims in about 2 minutes) and assume at most 600, 1,200 and 1,800 claims on the busiest network for the three classes; they are set from the v0.8.1 run. The update row does not include it: a planned restart or update keeps its claims and checks them at start-up ([command-authority.md](command-authority.md)). The stop timeout of the packaged service unit (AIO-263) is set from this row with a margin, so the service manager never kills a node that is still releasing.

### Terms

- **Resident memory** is the node process’s resident set size (RSS) as the kernel reports it, sampled once a second. Peak is the highest sample of the whole run. Steady is the mean of the samples in the hours that count (“Which rows are due in a run”), without the first of these hours after each start of the process, because a start settles in that time; the budget file holds that hour as a figure. It is not the container’s or control group’s memory figure, which also counts the page cache. RSS leaves out the files in `/run/kelva`, which live in a RAM file system, while the memory sum above includes those memory-held snapshots: a run adds them.
- **Point read in the workspace** is timed at the API: from the request that the workspace makes for a point to the end of the answer, on the box itself. What the browser and the network add is not in it, and the report says so.
- **Logical writes** are the bytes the node’s writers hand to files: SQLite pages written to the write-ahead log and again at checkpoint, Parquet and rollup files, snapshot files and logs. The resource meter counts them per writer (AIO-394), and each of its readings says whether it is counted, estimated or at most: SQLite says only how many pages of the log a checkpoint has dealt with, so what the checkpoint writes is at most that. The node logs the readings at its start, once an hour and at an orderly stop, and a run takes the difference of two lines. A run also reads the kernel’s per-process count of bytes sent to storage, beside the meter’s count; it is not always at least the logical figure, because a page rewritten before writeback counts once.
- **Device bytes** are what the flash itself writes after its own write amplification. They are a separate figure, read from the drive’s counters on real hardware only. The endurance arithmetic below links the two.

### Edge memory, line by line

The 1 GB steady budget is the sum below. It leaves 7 GB of an 8 GB box for Linux and its page cache, which SQLite and the Parquet reads lean on. With the assistant installed, its 512 MiB ceiling leaves 6.5 GB, and its run records (256 MB by default) count in the disk and daily write rows ([assistant-process.md](assistant-process.md)).

| Part | Steady budget | Basis |
| --- | --: | --- |
| Engine: 300 seeds, 2,000 fault-rule children, 190 terminal-unit children, 10 air handlers, 40 shadows | 160 MB | Estimated about 156 MB: seeds about 30 MB; fault-rule children about 40 MB at 20 KB each; terminal units 59 MB at the measured 310 KB each; air handlers about 15 MB, a guess; shadows about 12 MB as terminal units (next section) |
| Snapshots held in memory | 16 MB | Compressed, for active sequences and long-held shadows only: about 10 MB at the design load (finding 1) |
| Point table, bindings, claims | 32 MB | About 1 KB a point |
| Site model cache and the generated graph | 200 MB | Not measured; Oxigraph is measured in AIO-205 |
| History recorder, writer, seal job and the hot span in memory | 110 MB | 64 MB, the histories note’s target, plus the compressed copy of the hot span: 42 samples a second for 1.25 days is 4.5 million samples at 5.9 bytes, 27 MB, and open chunks of at most 14 MB (finding 2) |
| Drivers, with exchange logs of 2 MB a network | 64 MB | Troubleshooting note |
| API, event stream, TLS, agents’ route, web files | 128 MB | 107 MB is the sum of the API's own limits when all are full at once ([api-agent-interface.md](api-agent-interface.md), “How the node serves a request”); the other 21 MB, for web files, the agents’ route and the site link's tunnel, are a guess |
| Alarms, schedules, faults, journal | 64 MB | Guess |
| Log queue, flight recorder, log destinations | 16 MB | Flight recorder 8 MB on the edge class (64 MB on a server); up to 2 MB of buffers per destination ([logging.md](logging.md)) |
| What has no line of its own: the program, the stacks of its threads and SQLite's page caches | 60 MB | The meter shows it as `not_accounted`. A node with one rule took 40 MB in all after its start (test build, x86-64, 2026-12-25, AIO-394), nearly all of it this. The caches were almost empty then: about ten connections can take 2 MB each, and SQLite calls that a suggestion and no limit |
| Total steady | 850 MB, budget 1 GB |  |
| Peak extras: one seal, reads and exports at their limits | 320 MB | Read limits bound a query’s memory |
| Peak extras: the kernel's buffers of 144 connections | 57 MB | Not in the resident memory of the peak row: they count for the service's memory limit only ([api-agent-interface.md](api-agent-interface.md), “What the node holds in all”). Where that limit is not in force and the node compares its own resident memory, its alarm can come up to 57 MB late |
| Peak extras: two password checks at once | 40 MB | 19 MiB each, one on the listeners and one on the console |
| Peak extras: one plan or publish of a configuration change | 250 MB | One at a time (AIO-725), and it may run beside an export, which can take minutes. What it loads, the head and the changes together, has a limit on what it takes in memory (below). Measured by the build lead in release builds on Linux (arm64, glibc, in a container): one plan and publish takes 107 to 196 MB, and 212 MB at most where the plan ends in findings; 30 rounds in one process do not grow. The second graph that a publish loads beside the first ([site-model.md](site-model.md)) is not in it: AIO-205 measures the graph |
| Peak extras: two edits of a draft, and one act that only takes authority away | 24 MB | 8 MB each ([configuration-identity.md](configuration-identity.md), “The steps”). To be measured by AIO-1096 |
| Peak extras: older heads of the site configuration that hanging subsystems still hold | 48 MB | Planned for three, one for each hanging subsystem. A subsystem that hangs keeps the head it was given, and subsystems that hang on the same head share it, so only different heads count. Measured by the build lead at 27,000 points in a release build on Linux (AIO-733, 2026-12-23): 127 MB when none hangs, 139 to 143 MB with one older head and 154 to 174 MB with three, so three take 27 to 47 MB. Three is the number that is planned for and no upper limit: no limit holds a new head back because of it |
| Total of the peak extras | 739 MB, budget 0.75 GB |  |

The parser child ([supervision-recovery.md](supervision-recovery.md), “Untrusted heavy work”) is in neither sum, because it is a process of its own: up to 512 MB by default and for at most 60 s, one at a time, and for a short while two when a service runtime was given up, beside the node on the same box.

**Not in the sums: a service runtime that was given up.** Its tasks are not dropped, so it keeps its memory until its threads end: at most the API's 128 MB and what the other services on it held. Three may hang at one time, and no new one is built after the third, so that is up to three times the API's row, 256 MB above the table. `MemoryMax` is not raised for it. When it kills the node, that end is not counted toward the restricted start ([supervision-recovery.md](supervision-recovery.md), “Restarting the process”; design lead, 2026-12-23, AIO-756).

**What a plan may load** (design lead, 2026-12-22, AIO-725). The length of the text is no bound for memory, and neither is a number of values: an object with one member takes about 650 bytes and a number in a list 32 to 64, because a list grows by doubling. So the limit is on what the values take in memory, worked out in one pass over the stored text before anything is built from it. It is 210 MB for the head and the changes together, which leaves room inside the 250 MB for the rest of the work:

- A head has a limit of its own, lower than the whole by at least what one full call of changes needs. So a site at its limit can still be changed, and made smaller. A publish that would make a head past it is refused, never the next plan.
- The head and the changes together have the limit that keeps a plan inside 250 MB. A plan past it is refused and says by how much, and the draft is published in smaller pieces.
- A publish on a head that has moved holds rows of both heads. Where that would pass the limit, it is refused and planned again, which needs the present head alone.
- AIO-725 sets the numbers by measurement. Two drafts have to pass: 24,000 edited points on a head of 27,000, and 60,000 ordinary changes on a site without a revision. A site above about 27,000 points does not fit this. A plan and a publish that read by part are what it needs, and AIO-1315 builds them; it has no release yet (design lead, 2026-12-27). Storing a section in parts (AIO-1035) does not change what a plan loads.

The 8 GB floor holds this with room, and the sum would fit 4 GB. A 2 GB box (the size of that controller) would hold it only with the generated graph off, so 2 GB is not a supported class in the first release. On the server class the hot span in memory is about 1.4 GB (1,700 samples a second for 1.25 days), inside its 12 GB. At 300 to 350 GB a year, the server's 512 GB floor holds little more than a year of sealed history, so a server site that keeps more needs a larger disk or an archive target.

## Where the numbers come from

The engine publishes byte figures but no Arm timing, and the library publishes graph sizes. Everything else here is arithmetic on those two, with the assumptions named.

### Measured by the engine (Apple M5, arm64 macOS, Checked mode)

| Program | Graph size (CXF) | Loaded engine | Seed | One child | Snapshot, as captured | Frame time |
| --- | --: | --: | --: | --: | --: | --: |
| Guideline 36 cooling-only terminal unit controller, 213 blocks | 419 KB | 703 KB | 613 KB | 310 KB | 381 KB | 3.9 µs (slot entry), 6.9 µs (named) |
| Small test graphs | 1.4 to 1.9 KB | 6.4 to 9.5 KB | 5.4 to 7.9 KB | 2.1 to 3.5 KB | 1.0 to 1.5 KB | 0.1 to 0.3 µs |
| 46 Guideline 36 fixtures, mean | not given | not given | not given | not given | not given | 0.52 µs |

Two more engine figures matter. One snapshot of the controller asks for 4.4 MB in 12,236 allocations and peaks at 2.1 MB while it is taken. And about 220 KB of each controller child is its own copy of lists the seed already holds. Engine issues #1261 (a snapshot whose length follows the state, not the authored names) and #1262 (a child that shares the seed’s lists) would shrink both; the engine’s 17:45Z status of 19 December plans them for 0.14.0. Source: the engine’s `docs/benchmarks.md` at commit 377524cf.

The engine has since measured the snapshot of every fault rule and Guideline 36 program, as captured and compressed; that table is in [runtime-host.md](runtime-host.md), “How often”. Compressed, a fault rule is 4.0 KB on average and a Guideline 36 program 3.9 KB, largest 39 KB.

### Measured in the library

The 137 fault rules at library commit 37b6f1f have graphs of 5.7 KB to 124 KB: median 15 KB, 90th percentile 38 KB. The Guideline 36 terminal-unit airflow routine is 37 KB and the zone state routine 18 KB; these are reference routines, parts of a sequence, not a whole controller.

### Assumptions on top

- **A fault rule’s child memory scales with its graph size.** A child is 0.75 times the size of its graph for the controller and 1.5 to 1.8 times for the small test graphs, because a part of it does not grow with the graph. A median fault rule, a graph of 15 KB, is taken as 20 KB of child, which is on the safe side. A rule with a long moving window is far from that: AHU-0022 takes 1,070 KB (measured by the build lead, 2026-12-25, AIO-394), and ten of them would take the engine's row past its 160 MB. The node admits no such rule yet, and AIO-398 measures them before it does. A terminal-unit sequence is the measured controller, 310 KB of child. An air handler is several programs, each larger than a terminal unit; about 1.5 MB of child each is a guess. Seeds average about 100 KB: most loaded revisions are fault rules of 10 to 40 KB, and a few dozen are sequences of up to 613 KB. Snapshot sizes are not interpolated: they are the engine’s measured, compressed figures. The bench replaces every estimate here (AIO-398).
- **Arm is about 5 times slower than an M5 core** for the edge class, and the industrial PC’s processor about 2.5 times. Neither was measured; the engine has no Arm timing (OCE-1223 closed with byte figures only).
- **Engine CPU is negligible.** At the edge design load, 2,000 fault rules at 60 s, 190 terminal-unit sequences at 5 s and 10 air handlers at 1 s cost under 1 ms a second, less than 0.1 % of one core, even at five times the M5 figure. The input gate, output handling and snapshot capture are host time, not counted here; the 0.5-core scan budget covers them, and is there for safety, not because it will be used.
- **Flash endurance follows capacity.** With no rated write volume published for the edge module’s eMMC, the budget uses the worst case of the published guidance: endurance = capacity × erase cycles ÷ write amplification, with 1,000 cycles for TLC ([Raspberry Pi white paper](https://pip-assets.raspberrypi.com/categories/1261-transitioning/documents/RP-010155-WP-2-Transitioning%20from%20MLC%20to%20TLC%20flash%20memory%20on%20Raspberry%20Pi%20Compute%20Modules.pdf)) and amplification of 20 ([congatec AN50](https://www.congatec.com/fileadmin/user_upload/Documents/Application_Notes/AN50_eMMC_Lifetime.pdf)). A 64 GB eMMC then lasts 3.2 TB of writes: about 10 years at 0.9 GB a day, the budget less its reserve, and about 8.8 years if the reserve is spent too. That is where the 1 GB a day comes from. With typical figures (3,000 cycles, amplification 8) the same chip lasts over 60 years at that rate. A 32 GB eMMC lasts half as long in both cases, so 64 GB is the floor. An SSD in place of the eMMC is held to the drive rule below.
- **An industrial PC, a server or an edge box with an SSD uses the drive’s rated write volume.** The daily budget times 3,650 days must stay under half of the drive’s rated terabytes written. At the edge's 1 GB a day that asks for a drive rated for at least 7.3 TB.

## Findings that change accepted notes

The write budget, not the processor, is what the accepted notes broke. Two writers, state snapshots and the history hot store, would each have written 18 to 34 times the edge budget as the notes stood on 19 December. Both have a fix that keeps the notes’ intent.

The owner accepted the note with these findings on 19 December 2026. Only finding 1 needed an owner question (question 2); the others are engineering changes accepted with the note. Each is now in its home note: finding 1 and the snapshot share of finding 3 in [runtime-host.md](runtime-host.md) (“How often”, “Storage wear”), finding 2 in [histories.md](histories.md), finding 4 in runtime-host.md (“Instance states”) and AIO-397, finding 5 in runtime-host.md (AIO-195) and the restart-loop threshold in node-lifecycle-security.md (health points), finding 6 in [node-lifecycle-security.md](node-lifecycle-security.md) (health points) and finding 7 in [site-model.md](site-model.md) (“Two query paths”).

### 1. Snapshots are far larger than the runtime note assumed

As the notes stood on 19 December: the runtime note guessed 4 KB a snapshot. The engine measured 381 KB, as captured, for the 213-block cooling-only terminal unit controller, and the library’s graph sizes put a median fault rule near 15 KB. At the cadence then accepted (sequences every 60 s, fault rules every 15 min), uncompressed, the edge design load would have written about 18 GB a day: 15 GB from sequences and 3 GB from fault rules. Those figures used this note’s first guess of 35 KB for a terminal unit; with the measured 381 KB the sequences alone would write about 110 GB a day. One such controller writes 549 MB a day.

Decided: snapshots in two tiers, as the runtime host note now states them.

- **Memory tier.** In a RAM file system under `/run/kelva`: active sequences every 60 s, and shadows when a hold has lasted as long as the command lease. Fault rules never go to memory. It survives a process restart (a panic rebuild, a watchdog kill, a crash), which is the common restart. Compressed, it holds about 10 MB at the edge design load (190 terminal units, ten air handlers at about 91 KB, 40 shadows): about 2 MB with terminal units at the mean of 3.9 KB, about 10 MB at the largest of 39 KB, within the 16 MB line above.
- **Flash tier.** Active sequences on a cadence worked out from a share of the daily write budget: 300 MB a day at the edge (finding 3). One round at the edge design load is 1.65 MB compressed with the 190 terminal units at the mean of 3.9 KB, and about 8.3 MB at the largest of 39 KB (ten air handlers at about 91 KB either way), so the cadence is between about 8 and about 40 minutes. AIO-398 measures where a real load falls. The node works out the cadence from its own load and shows it. Fault rules and shadows go to flash only at an orderly stop, after their last frame: about 53 MB a stop at the edge design load (2,000 fault rules at 26.6 KB, as captured), and about 0.2 MB for 40 shadows, compressed. After a power cut, an instance continues only if its flash copy is inside the continuation limit; otherwise it starts fresh with an event, as the note already says.

When engine #1261 lands and a snapshot follows the state, the flash cadence tightens by itself. Decided by the owner on 19 December 2026 (question 2).

### 2. The history hot store scatters its writes

The histories note keyed hot rows by series and time and committed every 2 seconds. Each commit then touches about one storage page per series that changed: about 84 pages of 4 KB at the edge load, written once to the write-ahead log and again at checkpoint. That was estimated at 25 GB a day to carry 110 MB of samples, and measured at 33.7 GB on 22 December.

The first change, an engineering change accepted with the note, laid hot rows in arrival order with a per-series index in memory, and committed every 10 s on the edge and industrial classes (2 s on a server). The owner accepted the longer window with the note: a power cut loses up to 10 s of samples, and the start-up gap mark records that.

The storage pass measured that layout on 22 December at the edge load (3.6 million samples, one day; commits every 10 s, and every 2 s for the first layout, as the note had it):

| Layout | Written a day |
| --- | --: |
| One row a sample, keyed by series and time, every 2 s (the note at first) | 33.7 GB |
| One row a sample in arrival order (the first change) | 344 MB, and about 235 MB more to delete the sealed day |
| One compressed record a batch, in SQLite | 147 MB, and about 6 MB to delete |
| The same record in an append file, for comparison | 39 MB |

So the first change would have broken the 400 MB share too. Decided by the owner on 22 December (AIO-1041): one compressed record a batch, in the history SQLite file, and a compressed copy of the hot span in memory for reads ([histories.md](histories.md), “Hot store”). The commit intervals stay. Every commit is synced, which costs no more bytes and keeps the loss at one batch; a day has 8,640 syncs at 10 s and 43,200 at 2 s.

The copy costs about 27 MB on the edge and 1.1 GB on the server, and its open chunks at most 14 MB and 290 MB, counted in the history line above. AIO-118 builds it; AIO-123 measures logical bytes written a day and, where the drive reports them, device bytes, not only bytes per sample. The figures above are bytes handed to files on an x86-64 cloud machine with synthetic samples; flash is not measured until AIO-136.

### 3. The edge write budget, split

| Writer | Edge budget a day | As the notes stood on 19 December, edge load |
| --- | --: | --: |
| History hot store, seal and rollups | 400 MB | estimated at 25 GB, measured at 33.7 GB |
| Snapshots, flash tier | 300 MB | about 18 GB |
| Node store: configuration, ledger, journal, audit | 100 MB | not estimated |
| Logs: the log store's daily share, uncompressed bytes, and the system journal rate-limited ([logging.md](logging.md)) | 100 MB | not capped |
| Reserve | 100 MB |  |
| Total | 1 GB | over 40 GB |

The 300 MB snapshot share is the runtime host note’s setting too; it was proposed there at 0.5 GB, which with the other writers would have passed 1 GB before the reserve.

### 4. Warming can outlast a slow poll class

An instance stays in Warming until every required input has been good once, for at most 5 minutes. A bound input on the 5-minute poll class can take that long to arrive, so a node restart can push instances past the limit. The change: at start, drivers read every bound input once ahead of its poll class, active sequences’ inputs first (AIO-397). The sweep stays inside each network’s request budget, on MS/TP as on IP, so it never floods a trunk. The edge budget for that sweep is 60 s on IP networks; sites behind MS/TP routers take longer and keep the 5-minute limit.

### 5. Frame timing after a restart (engine PR #1256, 19 December)

- Every restart starts a new continuity tracker, so the first frame reads not continuous: a restart costs one frame of fault-rule evidence. A node in a restart loop hides faults, so three starts within an hour, this one and the two before it, raise a node alarm. The hour ends with this start, and the alarm goes once the run is an hour old.
  - **Only the boot clock measures the hour** (design lead, 2026-12-26, AIO-1100). Starts of one boot are compared by it. Across a reboot only the length of each run counts, from its start to its last journal entry, and the time in between counts as none. The time of day has no part in it: a clock chip that is hours behind is trusted at a first boot, and once it is put right, starts minutes apart would look hours apart.
  - **So the alarm can come too early but never too late.** A box that is switched on three times for a few minutes each has it, however far apart the days are. A run that ended in order counts whole. One that a power cut ended counts up to its last entry, and from v0.3.1 the daily check of the store leaves one every day (AIO-1269), so a run of more than about a day always counts as more than an hour.
- The frame clock must keep counting while the machine is suspended. Rust’s standard `Instant` does not on Linux; the clock port (AIO-244) uses the boot-time clock.
- After a detected clock loss, the host reads the time again before using it.
- Polls that drift inside the allowed window are told “can’t be sure” in 7 to 60 % of frames in the drifting modes; on-time polls in fixed-schedule mode, which Kelva uses, get none. The 5 % lateness budget is what keeps Kelva on the safe side of that.

### 6. Flash health must be a node point

The node reads the eMMC life estimates and pre-end-of-life flag from the kernel’s attributes for the device (`life_time` and `pre_eol_info` in sysfs), with no subprocess, or an NVMe drive’s percentage used from its health log. The kernel gives that log only to a process with administrative rights, which neither the node nor its updater has, so the reading is “unknown” (`needs_privilege`) until AIO-1101 settles who reads it (design lead, 2026-12-23). It publishes them as node health points (AIO-1303) and alarms at the pre-end-of-life warning, when 80 % of spare blocks are used, or when a life estimate says that the estimated life is used up. Each writer above also keeps a bytes-written counter, so the node can say which part is wearing the flash.

**The figures of an eMMC are those of the last boot of the box** (design lead, 2026-12-26, AIO-1100). Linux reads them from the card once, when it sets the card up, and its files show that copy (read in the kernel's source, not tried on a card). A restart of the node does not renew them. So the reading says how long ago the box was started, and the warning can come only after the next boot. At the daily writes of the budget an estimate moves one step of 10 % in about a year. AIO-1101 settles who reads the card anew between boots, together with the NVMe drive. A bench run that measures wear restarts the box before it reads.

### 7. The generated graph is the largest unknown in memory

The 200 MB for the site model and its Oxigraph graph is a guess. If AIO-205 measures more than that at 5,000 points, the graph path, which is already optional, is off by default on the edge class. With the 8 GB floor there is another answer, a larger budget for the graph; that is the owner's to choose, with the measurement attached.

## What the bench must prove at each milestone

Each tag that the table below gives a budget run (v0.6, v0.8.1, v0.10, v0.11 and v0.12) needs a recorded bench run that meets the rows due by then, on the class named. A row that falls due at a release without such a run, as at v0.3, v0.3.1 and v0.7.1, is shown there by the tests or the measurement of the issue that its “First checked” names, and the next budget run holds it too. The rows due are kept per class in a budget file in the repository, `bench/budgets/<class>.json` (AIO-396), which the soak run reads. The field stays simulated, as decided; the boards are compute hardware the node runs on, not field gear. Three bench tools come first, each with its issue: a **resource meter** inside the node, for memory per part and bytes written per writer (AIO-394), with frame lateness and flash life since v0.2 (AIO-1100); a **scale bench** that serves simulated BACnet devices with realistic change rates, up to 2,000 devices for the server class (AIO-395); and a **budget file** per class in the repository that a run is checked against (AIO-396), with the reader of a node's log (AIO-1266) and the runner (AIO-1268), all three in v0.6 (owner, 2026-12-26). A run of a build without the resource meter measures the process from outside: resident memory and the kernel’s count of bytes written (“Terms”). The meter's bytes of the node store's log are exact as long as no change was larger than SQLite's page cache holds, and it says `estimated` once one was, because such a change writes some pages more than once.

| Milestone | What the bench proves | Where | Passes when |
| --- | --- | --- | --- |
| v0.1 Thin slice | A first baseline; the thin slice builds and passes on arm64 (AIO-360) | Measured on 20 December by the build lead: macOS and a 2-core Linux container, debug build, one device, one rule, at rest | Recorded: 24 to 27 MB resident, 0.1 to 0.2 % of one core, memory flat over a minute. Logical bytes written were not measured at v0.1. No budget gate |
| v0.5 Watch and v0.5.1 Faults | Measurements, not gates: snapshot size, child memory and capture time of every library fault rule on arm64 (AIO-398); hot store bytes written a day and history timings (AIO-123) | x86-64 and an arm64 cloud VM | Tables recorded; the snapshot table sent to the engine team |
| v0.5.2 Install; the run follows the tag and holds no release | The tagged package on a real edge box for 14 days (the design lead's figure), about 500 points on 30 devices with the fault rules on, beside a simulated building on a machine of its own. A network cut, a controller that stops and returns, a wrong clock at a start, a full disk, 20 hard power cuts and one bundle restored elsewhere (AIO-1163). It takes no place of the run of v0.12 | An edge box with 8 GB and an SSD or eMMC | No write on the field side, no restart without a planned cause, no gap in the history that is not counted, a store that opens, the request budget kept. Memory, processor load, temperature, bytes written, flash life and the time to read the attention list with cases joined recorded. A fix of the node begins the 14 days again |
| v0.6 Command | Points, devices, history and 2,000 fault rules at the edge design load, read only towards the field. One publish that writes the whole configuration and one rename, for the write lock. Startup to API and to every instance built. History read times (AIO-400, after AIO-395 and AIO-396) | An arm64 cloud VM with 4 vCPU and 8 GB, the edge stand-in; a container held to 4 cores and 8 GB on a workstation for repeats | A run that begins before a UTC midnight and lasts until the day after it is sealed, so 30 h and the seal's own time (“How long a run has to be”): memory and logical daily writes met; processor load, write lock, startup, seal and read budgets met as stand-in figures |
| v0.8.1 Operate | Command, stop switch and alarm latency under the edge design load; ledger and audit writes inside the store budget; the orderly shutdown row (AIO-401). The first simulated year (AIO-1143). The first boundary search (AIO-399). Rows only real hardware shows begin on the edge reference box once the bench has one | Same, on an x86-64 VM of the same size too, plus the edge reference box if the bench has one | 7-day run with every row due by then met, the command, stop switch and alarm latencies as stand-in figures; the simulated year with every check due by then green; the load at which each class first breaks a budget, recorded |
| v0.10 Sequences | The full instance load: 2,000 fault rules, 200 sequences (10 air handlers), 40 shadows. Frame lateness. Shedding under a forced overload. An update across an engine pin with requalification. Snapshot tiers, with 50 killed processes and 50 simulated power cuts (the VM stopped hard) | Same, plus the industrial PC and server loads on larger VMs | Lateness 99th percentile under 5 % and update under 15 min, both as stand-in figures; every stop ends in a correct continue or fresh start and an intact store |
| v0.11 Agents | Agents and 10 workspace sessions on top of the full load. The generated graph’s memory (AIO-205) | Same | Lateness 99th percentile moves by under one percentage point (a stand-in figure); the edge default for the graph path decided |
| v0.12 First release | The run of the first release (below): the packaged node for 30 days at the edge design load beside the building simulator, on Arm and on x86-64 (AIO-218, AIO-404), and a simulated year. 7 days at the industrial PC and server loads (AIO-404) | An arm64 and an x86-64 cloud VM, each with 4 vCPU and 8 GB; larger VMs for the other loads | Every row that a VM can show green, the rows with the mark as stand-in figures; every scenario of the run with its expected result; the release notes name every row that is open |
| Once the bench has the edge box; holds no tag | The rows only real hardware shows: flash wear and life estimate, startup from power on with eMMC, Arm frame timing on the edge module, heat at 50 °C, 200 real power cuts (AIO-200), and the stand-in rows again | The edge reference box | No edge row still marked stand-in; flash life estimate implies at least 10 years |

**Which rows are due in a run** (design lead, 2026-12-26, AIO-396). Whoever starts a run names the release that it is for, and the budget file says for each row from which release on it is due. The runner holds no such figure, and has no default: a build between two releases still carries the version of the last one. It refuses a release that is older than the version of the node under test. A candidate counts as its release.

- **`due` in the file of the edge class** is the release that the row's “First checked” names. Where the cell goes on to other releases, the one written first counts: v0.6 for the sealed history of a year, v0.3 for the write lock.
- **`reference_box`** stands in the place of `due` where only the reference box can show the row. That is the same in every class that has a limit for it.
- **The larger classes** run first at v0.10. Of their other rows, those first checked at v0.10 Sequences are due from `0.10.0`, and the rest from `0.12.0`.
- **`not_set`** is a row without a limit for the class. It stands in the file with neither a limit nor a `due`, because a row that is missing is refused.
- **How long a run has to be.** The file says for each row how many hours at the load the run needs at least.
  - 24 hours that count (“When the load is judged” below) for steady memory, processor load and frame lateness.
  - 24 hours of the run for peak memory, the writes of a day, disk and heat.
  - 30 hours for the daily seal and for the sealed history of a year, which is what one day sealed, times 365. Both need a day that was at the load from one UTC midnight to the next, with no planned disturbance in it, and a day closes only 6 hours after its end ([histories.md](histories.md), “Sealed files”). The seal of a part of a day is no measurement.
  - None for every other row. Those are events and timings, and a run of any length shows them if they came up in it.
- **A run below the design load does not pass,** whatever its rows say. The file gives each line of the class's design load the release from which a run has to carry it. The report names each line that fell short, with what the run had.
  - From `0.3.0`: enabled points, field devices and change of value subscriptions.
  - From `0.6.0`: fault rules, the series recorded and the samples a day.
  - From `0.10.0`: active sequences with their two shares, shadow instances and program revisions.
  - From `0.11.0`: workspace and agent sessions.
  - From `0.12.0`: field networks, the burst and the timed fast capture.
  - In the two larger classes no line comes before `0.10.0`, and the sessions come with `0.12.0`.
- **When the load is judged.** Only in the hours that count: the whole run but its planned disturbances. Those are what the run's plan names, such as a start, a stop or a scenario. Each lasts from its beginning until the load stands again, and at most until an hour after its cause is over. The report lists each one with its times. The file holds the figures of this rule.
  - **The plan is fixed before the run starts,** with how often each disturbance comes, and the report carries it. What it does not name is no planned disturbance, and its hours count.
  - **At least half of the run has to count,** or it does not pass, whatever its rows say. The report gives the hours that count and their share. No run is excepted: one with many disturbances, as the 100 hard ends at v0.10, is made long enough. The half is a first figure and not measured.
  - A count, such as points, devices, rules or sessions, is what the node has running and not what it was asked for. It falls short when it was below its line for more than one hundredth of the hours that count. In 30 days that is about seven hours, so the report also names the longest single stretch below each line, with its times.
  - The samples a day are the mean over the hours that count.
  - The burst has to be reached once, for its 10 s, and the timed fast capture once, for an hour. A run that has to carry them makes both, at the larger loads too.
  - A field network that was left out by name when the run started does not count as short. The points and devices of the load are then on the other networks.
  - Steady memory, processor load and frame lateness are read in the hours that count, and so is every timing that a disturbance does not itself measure, such as a point read, a chart or the hold of the write lock. In a forced overload the node refuses such reads on purpose. The report shows the worst figure inside the disturbances beside each of them, and judges nothing by it. A timing that a disturbance is there to measure, such as a start, a shutdown or an update, is read in that disturbance.
  - **Peak memory is read in the whole run, a forced overload included.** The box has no more memory then than at other times, and shedding is there to stay inside it.
  - Every other row is read in the whole run, or in the days that the run's plan names for it.
- **What counts as inside.** A figure that equals its limit is inside. Where the table gives a range, as for the sealed history of a year, its upper end is the limit. GB and MB are decimal here: 10^9 and 10^6 bytes. A MiB is 2^20 bytes.
- **A row that is due** is green when it was measured and is inside its limit. In every other case it is red, and one red row fails the run. A row counts as “not measured” when the run was too short for it or its event did not come up. The report still shows a figure that there is.
- **A row that is not due** is neither. The report lists it by name with the release from which it is due, and with its figure where there is one. A figure over its limit is marked “over, not due” and stands in the summary: it does not fail the run, and it is a finding.
- **Where it ran.** A run says whether it is on the reference box or on a stand-in, and there is no default for that either. A row with `reference_box` is due only on the reference box, and there for every release. In the files of the edge and industrial PC classes, a row that a virtual machine shows only for another processor or disk has the mark `stand_in` (“The edge stand-in is a cloud virtual machine” lists them). A report from a stand-in shows that mark beside the result, green or red. The server class has no such row, because a virtual machine is its reference.
- **A run with no row that is due** does not pass. It says that nothing was due for that release, and so that it proves nothing. That is every run for v0.2.

A failed row is a finding, like a failed library vector: the budget is not loosened to pass. Either the node changes, or the budget changes by an owner decision with the run attached.

**The run of the first release** (AIO-1137). It takes the place of a pilot building, which left this plan on 23 December. The owner decided that day what must pass before v0.12 is tagged: a simulated year, and 30 days in real time on Arm and on x86-64. The owner also decided that v0.12 may ship with the rows open that only a board shows, and that the release notes say that no real building has run the version. How the run is made and judged, below, is the design lead's.

**What runs, and in what order.**

1. **The simulated year** of the whole node in one process ([building-simulator.md](building-simulator.md), “A simulated year”) passes on the commit that becomes `0.12.0-rc.1`, so before the stored formats freeze. It runs a test build of that commit, with the simulated clock and seeded identifiers. That build is never packaged, signed or published; the 30 days run the package built from the same commit.
2. **The 30 days** run a published candidate, installed as the guide says, on one arm64 and one x86-64 VM with 4 vCPU and 8 GB each. Both machines run the same candidate, the same site and the same calendar.
3. A fix that changes the node makes a new candidate, and both machines start again, unless the owner accepts less for that fix. The simulated year runs again on the new candidate's commit, beside the 30 days. Both have passed on the same code before the tag, unless the owner accepts less for that fix. A fix to the bench alone repeats what it touched.
4. `v0.12.0` differs from the candidate that passed in its version and changelog only. So from the first candidate to the tag the release has a branch of its own, which takes only its fixes, and `development` goes on and takes the same fixes. The steps, and the protection of that branch, which the owner sets, join [`docs/release.md`](../release.md) before the first candidate (AIO-1014).

A fault of a stored layout that is found after the first candidate is corrected in the code that reads and writes it. If that cannot be done, the owner chooses between two ways:

- **Ship with the fault** and correct it at the next minor version. Nothing starts again, the release notes name the fault, and the scenario or row that it broke counts as accepted by the owner, not as passed.
- **Convert in a later candidate.** This is an exception to the owner's rule that later candidates convert nothing ([configuration-identity.md](configuration-identity.md), question 7; [releases-and-channels.md](releases-and-channels.md), “Options rejected”). The layout gets a new number, the conversion is tested on a store that `0.12.0-rc.1` wrote, and it is a new candidate like any other: the year and both machines start again.

**The field.** The equipment goes on when a node stops, as in a building, so the simulator runs on a machine of its own, and one such machine may serve both sites from two processes. That shows whether equipment that went on holding the node's writes is found and released when the node returns. A cloud network usually carries no broadcast, so a tunnel that does joins each node to its field, set up by a script of the bench. There is one tunnel for each field network. It is encrypted, runs only between the run's own machines, is not routed further, and is removed at the end; nothing of it is in the package or the install guide. The two processes that serve the same site on one machine have a network namespace each. Taking a tunnel down is the lost network. The edge design load is spread over its four field networks like this:

| Network | Served by |
| --- | --- |
| Two BACnet/IP networks | The building simulator: 38 gate plants, which give the 190 terminal units and 38 air handlers, ten of them commanded; recorded and generated devices for the other points. It has more devices than the load's 100, which is the harder case: a budget row missed here is measured again at 100 devices, and that figure counts |
| One Haystack network | The pinned test server of [haxall-bench.md](haxall-bench.md), on the run's own private network |
| One Modbus TCP network | The test server of the Modbus driver's own lane (AIO-317). Reads only, as the driver has in v0.12 |

Everything that is commanded is modelled. A network that cannot be served when the run starts is left out by name, in the report and in the release notes.

**The clock.** On a VM without a proven host time reference the node refuses every claim but a person's ([runtime-host.md](runtime-host.md), “A virtual machine must be able to tell”), and the run would then prove little. So before day 1 each machine shows its clock profile as proven, with a reference that its host provides, and the setting that lifts the refusal stays off. By the provider's page the instance generation of the edge stand-in does not offer its network card's hardware clock, and later generations do; whether `ptp_kvm` works there was not tried. AIO-406 finds out. If it does not, the arm64 machine is of the first later generation that has a clock, the processor figures name the cores they were measured on, and the owner is told before the machine starts.

**The calendar.**

| Days | What happens |
| --- | --- |
| 0 | Install, setup, scan, publish, and the programs started |
| 1 to 14 | Nothing is disturbed. People (scripted clients of the API, but for the operator's day), schedules and agents use the node, and the plants' fault scripts run. Once between days 4 and 10, the simulator changes enough subscribed points for the burst of the design load, and once, on another of these days, a person starts its timed fast capture for an hour. The rows for a day and for growth are read here |
| 15 to 26 | The scenarios marked D below, one at a time, with at least 12 quiet hours after each, at times of day that the run's seed chooses |
| 27 to 30 | Nothing is disturbed. The node's mean resident memory is at most 5 % above that of days 11 to 14, as day 14 is at most 5 % above day 3 (a proposal, set again from the 7-day run of v0.8.1). Bytes written stay in their budget row, and each table inside the bound that its note gives |

An event of the host that the provider reports is recorded, and the scenario or the quiet span that it broke is repeated.

**The scenarios** (AIO-217 builds them, first for the bench). This table is the list of the first release's exit scenarios from now on.

| Scenario | Expected result |
| --- | --- |
| A person overrides a point with an end time | Written, read back, ended at its time, the slot released, and the plant's own control takes over |
| Schedules through workdays, weekends and a holiday | Every change at its local time |
| The plants' fault scripts | A case for each fault scripted after its rule went live, as the expected-results file says, and no other case on a modelled device. Cases on replayed devices are listed and read by a person |
| A sequence goes through shadow, promotion and roll back | Nothing written in shadow; writes after promotion; every slot released after the roll back |
| An agent acts inside its grant and tries to act outside it | The first is done and journaled, the second refused and journaled |
| D: agents stop switch | Agents' claims are withheld within 1 s and then released, paced, inside the time of the orderly shutdown row; everything else goes on |
| D: all automation stop switch | Every automation output is withheld within 1 s and then released, paced, inside the time of the orderly shutdown row; a person can still write; nothing starts again until a person resets it |
| D: AI off for two days that hold a workday and a day of the weekend: an override with an end time, the schedule changes of both days, a scripted fault, and a sequence that was already in shadow is promoted and rolled back | The same results as with AI on |
| D: ten devices go silent for 30 minutes | Their points go stale and then down, never good; one alarm for each device; a counted gap in the history; claims reconciled when the devices return |
| D: a field network is down for an hour | Its devices' points go stale and then down, never good; one alarm for the network, with its devices counted under it; a counted gap in the history; claims reconciled when it returns; the other networks undisturbed |
| D: the node process is killed | Back in the budget's startup time; each instance continues or starts fresh as its note says; no claim is left without an owner |
| D: the VM is stopped hard and started after 10 minutes | The same, with an intact store. The time it was down can be read from the journal and is a counted gap in the history. The equipment held the node's writes meanwhile, and each is taken up again or released |
| D: update, roll back, update again, from the candidate to one built from the same code with the next candidate number | **Update:** claims are kept and checked at start-up, and what is left of the agents' claims is ended first. **Roll back:** claims are released first; the node starts on the store from before the update with automation stopped; what was recorded since then is in the displaced files, and the journal names them. **Update again,** which a person asks for by name because the version is on the failed list, after a person has reset the stop: as the first update. No gap in the history that is not counted or listed as displaced |
| D: each node's backup is restored on a clean machine of the same architecture, which runs for that day only | It starts with all automation stopped and writes off, as a copy with a new site id and its networks disabled |
| D: a person works through an operator's day | Every step of the scenario's list has a screen, and each problem found is an issue. The list is part of the scenario. It is the scripted day of [simulation-bench.md](simulation-bench.md), “The operator's day”, worked here by a person (AIO-217). Best a person who did not build the workspace |

**What fails the run:** a budget row that is missed; a scenario with another result; a restart of the node that no scenario explains; after a planned shutdown at the end, a claim or a slot that the node wrote and that is still on a device, unless the shutdown lists it as one it leaves; a gap in the history that is not counted; two machines whose scenario results differ without a reason that the report gives. The cause is fixed, never the expectation. A row that contradicts the note it comes from is corrected by a pull request that names that note, and the scenario is repeated.

The simulator's processor time and memory are reported apart and are not the node's. The run starts only after the owner has approved its machines: the two nodes, the simulator's, and the two for the restored backups. It says nothing about the habits of real controllers, about disturbing a BMS that is already there, about a real site's network, or about how hardware ages, and the release notes say so.

**Boundary runs in containers and cloud VMs** (owner, 19 December). Besides the pass-or-fail runs above, the bench raises load step by step until a budget breaks, to find where each class’s limit really is. These runs need no box: locally in Docker with the container held to a class’s cores and memory, and on cloud virtual machines (Arm VMs for the edge rows, small x86 for the industrial PC, larger ones for the server class and long soaks). They prove memory and history throughput, and show the rows that the next part lists as stand-in figures for the edge class. They cannot prove flash wear, eMMC startup time, Arm timing on the edge module or heat, which need the edge box itself. The search also runs the edge design load once in 4 GB and records the result; it is not a gate.

**The edge stand-in is a cloud virtual machine** (owner, 22 December). Until the bench has the reference box, the edge rows run on an arm64 cloud VM with 4 vCPU and 8 GB, of the generation whose cores are Armv8.2-A as the board's are (the instance type is in Sources). Four cores and 8 GB are the board's own figures, so memory, bytes written, write counts and behaviour under load carry over. These do not:

| What differs | On the VM | On the board |
| --- | --- | --- |
| Core speed, and so frame time, seal time and startup | A server core with a server's caches | A Cortex-A76 at 2.4 GHz, slower by an amount that only the board shows |
| Storage | A network volume with a write rate and a latency of its own | eMMC or a small SSD: commit time, the 50 ms write lock, wear and power cuts |
| Memory page size | 4 KB with the usual distributions | 16 KB with the board maker's kernel, so resident memory can read higher |
| Clock, watchdog, heat | The host's | A clock chip that keeps time only with a battery fitted; a hardware watchdog; the enclosure |
| Memory limits of a service | In force | Off until the kernel's command line turns them on ([node-lifecycle-security.md](node-lifecycle-security.md), “The service unit”) |

**A row that rests on one of these is met on the VM for the tag, marked “stand-in”, and stays open until the reference box has shown it.** That no longer holds the v0.12 tag (owner, 23 December); the release notes name the rows that are open. These are startup, the daily seal, processor load, the read times, the write lock, the command, stop switch and alarm latencies, frame lateness, the time from an accepted frame to its write, and the update time. The milestone table and the bench's results mark the same rows. Resident memory is read again on the box, because of the page size. Flash wear, real power cuts, the hardware watchdog and heat have no stand-in figure at all.

The owner also has an 8 GB board with the edge module's processor and may bring it to the bench; no date is set. It counts as an edge reference box from the day it joins, booted from an SSD or eMMC module, never a microSD card, and shows the rows of the table above. Its timing carries over to the module; wear on its SSD says nothing about the module's eMMC.

## Owner questions

Three choices were the owner’s. Each went to the owner as a card, one at a time, with the recommendation first.

| # | Question | Recommended | Other options | Answer |
| --- | --- | --- | --- | --- |
| 1 | How large a site must the edge class carry at the first release? | 5,000 points and 100 devices; parity with the studied BMS controller (10,000 and 200) as a later aim once snapshots and child copies shrink | 10,000 and 200 now; 2,500 and 50 | Decided 19 December 2026: 5,000 points and 100 devices, as recommended |
| 2 | How should instance snapshots be stored, given they are about 100 times larger than assumed? | Two tiers: memory at the accepted cadence for process restarts, flash at every orderly stop and at the slowest cadence the write budget allows | Keep flash snapshots at the accepted cadence and require industrial PC storage; hold sequences back until engine #1261 lands | Decided 19 December 2026: two tiers, as recommended |
| 3 | When should the bench get its reference boxes? | At v0.2: one edge box (8 GB, 64 GB), one 4 GB edge floor board and one industrial PC. The server class runs as a virtual machine | With the pilot hardware (AIO-21); measure only on GitHub’s arm64 runners, which are server cores with no eMMC | Decided 19 December 2026: wait for AIO-21, not as recommended. Until then the bench runs in capped containers and cloud VMs. Decided 22 December 2026 for the edge box: the edge reference box, emulated on a cloud VM until a real site is close. Decided 23 December 2026: v0.12 ships on the VM runs before the box has run (AIO-1137). The 4 GB floor board leaves the plan (design lead) |

The bench stays simulation only for the field (decided 19 December). Question 3 was about the computer the node runs on. Until the bench has the boxes, every row that a container or VM can show is checked without them. The risk carried to the boxes is the rows marked stand-in and the rows only the edge box shows: device-level flash wear, eMMC startup, Arm timing on the edge module and heat. Logical bytes written a day are counted from v0.5, so the snapshot and hot-store fixes are checked early.

## What was checked and what was not

Checked on 19 December 2026: the engine’s byte and time figures (`docs/benchmarks.md`, engine development at 377524cf); the size of every fault-rule graph (library development at 37b6f1f); engine issues #1261 and #1262 are open with no milestone; the hardware facts in the first table, from the pages below; the frame timing rules from the engine agent’s update of 19 December, relayed by the owner. On 20 December: the v0.1 baseline, measured by the build lead, and the orderly release of 250 claims.

Not checked: any time on Arm or on the industrial PC’s processor; memory per fault rule, per terminal-unit child beyond the one measured controller, or per air handler; Oxigraph memory; SQLite write amplification on flash (since 22 December the bytes handed to files are measured, finding 2); whether the edge module’s eMMC supports a pSLC mode, and its rated write volume (none is published); the candidate industrial PC’s memory ceiling; industrial NVMe rated write volumes; any server price. The run plan is not costed against the bench account’s monthly limit: the 7-day soaks from v0.8.1, the 30 days of the first release and the larger server VMs need that check before they are scheduled.

On 23 December: the generations of instances whose network card offers its hardware clock to a guest, from the provider's page. Not checked: whether `ptp_kvm` works on any of them; whether the tunnel between the node and its field carries BACnet broadcast; how long the scenarios take; how long a simulated year of a whole node takes. Nothing of the first release run was tried.

On 22 December: the board's figures, from the product brief (July 2026); the kernel's page size, memory control group setting and clock chip driver, from the board maker's kernel sources; the cloud instance's figures. Not checked: any of these on a running board.

### Sources

- [Raspberry Pi Compute Module 5 product page](https://www.raspberrypi.com/products/compute-module-5/) and [product brief](https://pip-assets.raspberrypi.com/categories/944-raspberry-pi-compute-module-5/documents/RP-008181-DS-10-cm5-product-brief.pdf): the edge module; cores, memory and eMMC options with their part numbers, −20 to 85 °C, production to January 2036
- [Raspberry Pi kernel sources](https://github.com/raspberrypi/linux/tree/rpi-6.12.y): `bcm2712_defconfig` (16 KB pages) and `bcm2712-rpi.dtsi` (`cgroup_disable=memory` on the kernel command line)
- [AWS C6g instances](https://aws.amazon.com/ec2/instance-types/c6g/): the edge stand-in, c6g.xlarge, 4 vCPU and 8 GiB; [its cores](https://github.com/aws/aws-graviton-getting-started) are Neoverse N1
- [AWS, hardware clock of an instance](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/configure-ec2-ntp.html): the instance families that offer it, from the seventh generation on; C6g is not among them. The x86-64 machine of the first release run is chosen from the same list, with 4 vCPU and 8 GiB
- [Tom’s Hardware CM5 review](https://www.tomshardware.com/raspberry-pi/raspberry-pi-compute-module-5-review): eMMC read 343 MB/s, write 106 MB/s, 2.65 W idle, 6.7 W under load, boot about 18 s
- [Raspberry Pi white paper on MLC to TLC flash](https://pip-assets.raspberrypi.com/categories/1261-transitioning/documents/RP-010155-WP-2-Transitioning%20from%20MLC%20to%20TLC%20flash%20memory%20on%20Raspberry%20Pi%20Compute%20Modules.pdf) and [PCN 52, CM5 eMMC sources](https://pip-assets.raspberrypi.com/categories/1323-pcn/documents/RP-010100-PC-2-PCN%2052_%20CM5%20Alternative%20sources%20of%20eMMC.pdf): TLC 1,000 to 3,000 erase cycles, a TLC 64 GB part from 1 June 2026
- [congatec AN50, eMMC lifetime](https://www.congatec.com/fileadmin/user_upload/Documents/Application_Notes/AN50_eMMC_Lifetime.pdf): the endurance formula, write amplification 8 to 20, the life estimate registers
- [RevPi Connect 5 documentation](https://revolutionpi.com/documentation/revpi-connect-5) and [RS listing](https://uk.rs-online.com/web/p/ipc-industrial-computers/0428432): an example of a carrier for the edge module; CM5, TPM 2.0, 24 V, −25 to 60 °C
- [OnLogic CL260 at CNX Software](https://www.cnx-software.com/2026/01/21/onlogic-cl260-fanless-intel-n150-n250-industrial-mini-pc-offers-rs232-rs485-terminal-block-12-24v-dc-input/): the industrial PC candidate; Intel N150, 8 GB, NVMe, TPM 2.0, 0 to 50 °C
- [JACE 9000 data sheet](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/jace/2023-0004-JACE9000-DataSheet.pdf) and [JENEsys PC-9000 data sheet](https://www.lynxspring.com/wp-content/uploads/2024/06/JENEsys-PC-9000-Data-Sheet.pdf): the studied BMS controller; i.MX 8M Plus at 1.6 GHz, 2 GB, 8 GB eMMC, licences up to 200 devices and 10,000 points
