# Kelva performance budget per hardware class (AIO-393)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-393). This file is now the source: amend it by pull request.


Design note, no code, accepted by the owner on 19 December 2026. It sets what a Kelva site node must carry on three classes of hardware, and what the simulation bench must prove before each milestone tag. Every figure is a budget or an estimate, not a measurement, unless the table says measured.

**Since acceptance.** The runtime host note now holds the snapshot rule in its final form, after the later note on engine time and outages: fault rules are snapshotted to flash only at an orderly stop, and only active sequences use the memory tier and the budgeted flash cadence ([runtime-host.md](runtime-host.md), “What the host stores”). The hot store change in finding 2 is now in [histories.md](histories.md). The reference boxes wait for the pilot hardware (AIO-21); until then the budget runs use capped containers, cloud virtual machines and the owner’s 8 GB board as the edge stand-in.

## The three hardware classes

Kelva sets one budget per class, not per product, so an integrator can pick any box that meets the class floor. Each class has a floor (the smallest box we support) and a reference box (what the bench measures on).

|  | Edge (Pi-class) | Industrial PC | Server |
| --- | --- | --- | --- |
| Reference box | [RevPi Connect 5](https://revolutionpi.com/documentation/revpi-connect-5): a [Compute Module 5](https://www.raspberrypi.com/products/compute-module-5/) in a 24 V DIN-rail case | [OnLogic CL260](https://www.cnx-software.com/2026/01/21/onlogic-cl260-fanless-intel-n150-n250-industrial-mini-pc-offers-rs232-rs485-terminal-block-12-24v-dc-input/), Intel N150 | A virtual machine or a small rack server, x86-64 or arm64 |
| Processor | 4 Arm Cortex-A76 cores at 2.4 GHz | 4 cores, up to 3.6 GHz, 6 W | 8 vCPU |
| Memory: floor / reference | 4 GB / 8 GB | 8 GB / 16 GB | 16 GB / 32 GB |
| Storage: floor / reference | 64 GB eMMC / 64 GB eMMC | 256 GB industrial NVMe / 512 GB | 512 GB / 1 TB data-centre SSD |
| Kind of flash | TLC eMMC, 1,000 to 3,000 erase cycles | TLC NVMe with a rated write volume | Data-centre SSD |
| Key store | TPM 2.0 on the RevPi; none on a bare CM5 | TPM 2.0 | vTPM or none (key file) |
| Temperature | −25 to 60 °C | 0 to 50 °C (CL260); −40 to 70 °C models exist | Machine room |
| Price, one unit | CM5 8 GB / 32 GB list $200; RevPi Connect 5 about £623 | From $641 (8 GB, 128 GB) | Site IT |

The edge class is the one that binds. every budget below is set so that a 4 GB, 64 GB eMMC box still runs the edge design load, and the industrial PC and server carry more of the same software, never different software.

For scale, the current field controller of the studied BMS (see [bms-coexistence.md](bms-coexistence.md)) is a 4-core Cortex-A53 at 1.6 GHz with 2 GB of memory and 8 GB of eMMC. Its largest licence is 200 devices and 10,000 points ([Tridium data sheet](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/jace/2023-0004-JACE9000-DataSheet.pdf), [Lynxspring PC-9000](https://www.lynxspring.com/wp-content/uploads/2024/06/JENEsys-PC-9000-Data-Sheet.pdf)). The edge class has faster cores and two to four times the memory, so parity with that controller is a fair long-run aim for it. It is not the first-release aim, for the reasons in the findings section.

32-bit Arm and a bare Raspberry Pi 5 with a microSD card are not supported classes. The runtime note already excludes 32-bit Arm, and an SD card fails the storage write budget.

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
| of which air-handler size (a 213-block Guideline 36 controller) | 10 | 50 | 200 |
| Shadow instances at once | 40 | 200 | 800 |
| Distinct program revisions loaded | 300 | 600 | 1,000 |
| History: series recorded | 5,000 | 25,000 | 100,000 |
| History: average samples a second | 42 (one a point every 2 min) | 420 (one a minute) | 1,700 (one a minute) |
| History: burst for 10 s | 1,000/s | 5,000/s | 20,000/s |
| Timed fast capture (commissioning) | 50 points at 1 s | 200 points at 1 s | 500 points at 1 s |
| Workspace sessions at once | 10 | 25 | 50 |
| Agent sessions at once | 2 | 5 | 10 |

The engine is not what limits these counts. The limits are memory, flash writes, startup time and, outside the node, the field networks: a BACnet MS/TP trunk behind a router answers a few requests a second, so 100 devices on MS/TP take minutes to read in full whatever box the node runs on.

## Budgets per class

At its design load, a node on each class stays inside these limits for 30 days. A limit is a test the bench runs, and the node checks the same limits itself: memory, scan time and daily flash writes are admission checks. A deployment that would cross one is refused with the numbers shown, as the runtime note already does for scan time and memory.

| Budget | Edge | Industrial PC | Server |
| --- | --: | --: | --: |
| Node memory, steady (resident) | 1 GB | 4 GB | 12 GB |
| Node memory, peak | 1.5 GB | 6 GB | 16 GB |
| Scan threads, all together | 0.5 core | 0.5 core | 1 core |
| Whole node, mean over a day | 25 % of all cores | 25 % | 25 % |
| Whole node, worst minute (daily seal aside) | 60 % | 60 % | 60 % |
| Daily seal of history | 10 min of one core | 10 min | 15 min |
| Logical writes to storage a day | 1 GB (64 GB eMMC) | 10 GB | 50 GB |
| Disk for node versions, store and journal | 4 GB | 8 GB | 16 GB |
| Sealed history a year | 3 to 5 GB | 26 to 52 GB | 100 to 200 GB |
| Power on to node process started | 30 s | 20 s | not set |
| Process start to API answering | 10 s | 5 s | 5 s |
| Process start to every instance built | 30 s | 30 s | 60 s |
| Process start to active sequences running (IP field networks) | 90 s | 90 s | 120 s |
| Update across an engine pin, requalification included | 15 min | 10 min | 10 min |
| Frame start lateness, 99th percentile | 5 % of the period | 5 % | 5 % |
| Frame start lateness, never above | 25 % of the period | 25 % | 25 % |
| Accepted frame to write handed to the driver, 99th percentile | 250 ms | 250 ms | 250 ms |
| A person’s command to device write sent, 95th percentile | 1 s | 1 s | 1 s |
| Stop switch to every automation output withheld | 1 s | 1 s | 1 s |
| Sample to alarm on the event stream, 95th percentile | 2 s | 2 s | 2 s |
| Point read in the workspace, 95th percentile | 100 ms | 50 ms | 50 ms |
| One year of one point as a chart | 2 s | 1 s | 1 s |
| 24 hours raw of 10 series | 1 s | 0.5 s | 0.5 s |
| No thermal throttling at enclosure air of | 50 °C | 45 °C | not set |

The never-above lateness of a quarter period is the engine’s frame continuity tolerance (engine PR #1256), so a frame later than that is reported as not continuous. The 5 % figure keeps the node far from that edge.

### Edge memory, line by line

The 1 GB steady budget is the sum below. It leaves 3 GB of a 4 GB box for Linux and its page cache, which SQLite and the Parquet reads lean on.

| Part | Steady budget | Basis |
| --- | --: | --- |
| Engine: 300 seeds, 2,000 fault-rule children, 200 sequence children, 40 shadows | 120 MB | Estimated about 75 MB from the engine’s byte figures and the library’s graph sizes (next section) |
| Snapshots held in memory | 64 MB | About 40 MB for the design load (next section) |
| Point table, bindings, claims | 32 MB | About 1 KB a point |
| Site model cache and the generated graph | 200 MB | Not measured; Oxigraph is measured in AIO-205 |
| History recorder, writer and seal job | 64 MB | The histories note’s target |
| Drivers, with exchange logs of 2 MB a network | 64 MB | Troubleshooting note |
| API, event stream, TLS, agents’ route, web files | 128 MB | Guess |
| Alarms, schedules, faults, journal | 64 MB | Guess |
| Total steady | 736 MB, budget 1 GB |  |
| Peak extras: one seal, reads and exports at their limits | 320 MB, budget 0.5 GB | Read limits bound a query’s memory |

The 4 GB floor holds this with room. A 2 GB box (the size of that controller) would hold it only with the generated graph off, so 2 GB is not a supported class in the first release.

## Where the numbers come from

The engine publishes byte figures but no Arm timing, and the library publishes graph sizes. Everything else here is arithmetic on those two, with the assumptions named.

### Measured by the engine (Apple M5, arm64 macOS, Checked mode)

| Program | Graph size (CXF) | Loaded engine | Seed | One child | Snapshot | Frame time |
| --- | --: | --: | --: | --: | --: | --: |
| Guideline 36 cooling-only controller, 213 blocks | 419 KB | 703 KB | 613 KB | 310 KB | 381 KB | 3.9 µs (slot entry), 6.9 µs (named) |
| Small test graphs | 1.4 to 1.9 KB | 6.4 to 9.5 KB | 5.4 to 7.9 KB | 2.1 to 3.5 KB | 1.0 to 1.5 KB | 0.1 to 0.3 µs |
| 46 Guideline 36 fixtures, mean | not given | not given | not given | not given | not given | 0.52 µs |

Two more engine figures matter. One snapshot of the controller asks for 4.4 MB in 12,236 allocations and peaks at 2.1 MB while it is taken. And about 220 KB of each controller child is its own copy of lists the seed already holds. Engine issues #1261 (a snapshot whose length follows the state, not the authored names) and #1262 (a child that shares the seed’s lists) would shrink both; the engine’s 17:45Z status of 19 December plans them for 0.14.0. Source: the engine’s `docs/benchmarks.md` at commit 377524cf.

### Measured in the library

The 137 fault rules at library commit 37b6f1f have graphs of 5.7 KB to 124 KB: median 15 KB, 90th percentile 38 KB. The Guideline 36 terminal-unit airflow routine is 37 KB and the zone state routine 18 KB.

### Assumptions on top

- **Memory and snapshot size scale with graph size.** Between the small graphs and the controller, a child is 0.75 to 1.4 times the graph size and a snapshot 0.75 to 0.9 times it. So a median fault rule is about 20 KB of child and 15 KB of snapshot, and a terminal-unit sequence about 45 KB and 35 KB. These are interpolations from two points and the bench replaces them.
- **Arm is about 5 times slower than an M5 core** for the edge class, and the Intel N150 about 2.5 times. Neither was measured; the engine has no Arm timing (OCE-1223 closed with byte figures only).
- **Engine CPU is negligible.** At the edge design load, 2,000 fault rules at 60 s, 190 terminal-unit sequences at 5 s and 10 air handlers at 1 s cost under 1 ms a second, less than 0.1 % of one core, even at five times the M5 figure. The 0.5-core scan budget is there for safety, not because it will be used.
- **Flash endurance follows capacity.** With no rated write volume published for Compute Module eMMC, the budget uses the worst case of the published guidance: endurance = capacity × erase cycles ÷ write amplification, with 1,000 cycles for TLC ([Raspberry Pi white paper](https://pip-assets.raspberrypi.com/categories/1261-transitioning/documents/RP-010155-WP-2-Transitioning%20from%20MLC%20to%20TLC%20flash%20memory%20on%20Raspberry%20Pi%20Compute%20Modules.pdf)) and amplification of 20 ([congatec AN50](https://www.congatec.com/fileadmin/user_upload/Documents/Application_Notes/AN50_eMMC_Lifetime.pdf)). A 64 GB eMMC then lasts 3.2 TB of writes, which is 10 years at 0.9 GB a day. That is where the 1 GB a day comes from. With typical figures (3,000 cycles, amplification 8) the same chip lasts over 60 years at that rate.
- **An industrial PC or server uses the drive’s rated write volume.** The daily budget times 3,650 days must stay under half of the drive’s rated terabytes written.

## Findings that change accepted notes

The write budget, not the processor, is what the accepted notes break. Two writers, state snapshots and the history hot store, would each write ten times the edge budget as the notes stand today. Both have a fix that keeps the notes’ intent.

### 1. Snapshots are far larger than the runtime note assumed

The runtime note guessed 4 KB a snapshot. The engine now measures 381 KB for one air-handler controller, and the library’s graph sizes put a median fault rule near 15 KB. At the accepted cadence (sequences every 60 s, fault rules every 15 min) the edge design load writes about 18 GB a day: 15 GB from sequences and 3 GB from fault rules. One air-handler controller alone writes 549 MB a day.

Proposed: snapshots in two tiers.

- **Memory tier.** At the accepted cadence, in a RAM file system under `/run/kelva`. It survives a process restart (a panic rebuild, a watchdog kill, a crash), which is the common restart. It costs about 40 MB of memory at the edge design load, counted above.
- **Flash tier.** Written at every orderly stop (update, reboot, shutdown) and otherwise at the slowest cadence the daily write budget allows. The node works out that cadence and shows it. After a power cut, an instance continues only if its flash copy is inside the continuation limit; otherwise it starts fresh with an event, as the note already says.

When engine #1261 lands and a snapshot follows the state, the flash cadence tightens by itself. Decided by the owner on 19 December 2026 (question 2).

### 2. The history hot store scatters its writes

The histories note keys hot rows by series and time and commits every 2 seconds. Each commit then touches about one storage page per series that changed: about 84 pages of 4 KB at the edge load, written once to the write-ahead log and again at checkpoint. That is roughly 25 GB a day to carry 110 MB of samples. This is arithmetic and needs a measurement, but the direction is clear.

Proposed, as an engineering change with no owner question: lay hot rows in arrival order with no per-series index on disk, keep today’s per-series index in memory, and commit every 10 s on the edge and industrial classes (2 s on a server). That brings the edge load near 0.3 GB a day. A power cut then loses up to 10 s of samples, and the start-up gap mark already records that. AIO-118 builds it; AIO-123 measures bytes written to the device a day, not only bytes per sample.

### 3. The edge write budget, split

| Writer | Edge budget a day | Today’s notes, edge load |
| --- | --: | --: |
| History hot store, seal and rollups | 400 MB | about 25 GB |
| Snapshots, flash tier | 300 MB | about 18 GB |
| Node store: configuration, ledger, journal, audit | 100 MB | not estimated |
| Logs (journal capped and rate limited) | 100 MB | not capped |
| Reserve | 100 MB |  |
| Total | 1 GB | over 40 GB |

### 4. Warming can outlast a slow poll class

An instance stays in Warming until every required input has been good once, for at most 5 minutes. A bound input on the 5-minute poll class can take that long to arrive, so a node restart can push instances past the limit. Proposed: at start, drivers read every bound input once ahead of its poll class, active sequences’ inputs first. The edge budget for that sweep is 60 s on IP networks; sites behind MS/TP routers take longer and keep the 5-minute limit.

### 5. Frame timing after a restart (engine PR #1256, 19 December)

- Every restart starts a new continuity tracker, so the first frame reads not continuous: a restart costs one frame of fault-rule evidence. A node in a restart loop hides faults, so three restarts in an hour raise a node alarm.
- The frame clock must keep counting while the machine is suspended. Rust’s standard `Instant` does not on Linux; the clock port (AIO-244) uses the boot-time clock.
- After a detected clock loss, the host reads the time again before using it.
- Polls that drift inside the allowed window are told “can’t be sure” in 7 to 60 % of frames in the drifting modes; on-time polls in fixed-schedule mode, which Kelva uses, get none. The 5 % lateness budget is what keeps Kelva on the safe side of that.

### 6. Flash health must be a node point

The node reads the eMMC life estimate and pre-end-of-life flag (`mmc extcsd read`: `DEVICE_LIFE_TIME_EST_TYP_A/B`, `PRE_EOL_INFO`) or an NVMe drive’s percentage used, publishes them as node health points (AIO-266) and alarms at the pre-end-of-life warning, when 80 % of spare blocks are used. Each writer above also keeps a bytes-written counter, so the node can say which part is wearing the flash.

### 7. The generated graph is the largest unknown in memory

The 200 MB for the site model and its Oxigraph graph is a guess. If AIO-205 measures more at 5,000 points, the graph path, which is already optional, is off by default on the edge class.

## What the bench must prove at each milestone

Each milestone tag needs a recorded bench run that meets the rows due by then, on the class named. The field stays simulated, as decided; the boards are compute hardware the node runs on, not field gear. Three bench tools come first: a **resource meter** inside the node (memory per part, bytes written per writer, frame lateness, flash life), a **scale bench** that serves hundreds of simulated BACnet devices with realistic change rates, and a **budget file** per class in the repository that a soak run is checked against.

| Milestone | What the bench proves | Where | Passes when |
| --- | --- | --- | --- |
| v0.1 Thin slice | The thin slice builds and passes on arm64 (AIO-360); a first baseline of memory and bytes written | x86-64 and the GitHub arm64 runner | Baseline recorded; no budget gate yet |
| v0.2 Watch | Points, devices, history and 2,000 fault rules at the edge design load, read only. Snapshot size of all 137 fault rules on arm64. The hot store layout, as bytes written a day. Startup to API and to every instance built. History read times | A container held to 4 cores and 4 GB, and an arm64 cloud VM | 24 h run: memory, logical daily writes, startup and read budgets met; snapshot table sent to the engine team |
| v0.3 Command | Command, stop switch and alarm latency under the edge design load; ledger and audit writes inside the store budget. The first boundary search | Same | 7-day run with every v0.2 and v0.3 row met; the load at which each class first breaks a budget, recorded |
| v0.4 Sequences | The full instance load: 2,000 fault rules, 200 sequences (10 air-handler size), 40 shadows. Frame lateness. Shedding under a forced overload. An update across an engine pin with requalification. Snapshot tiers, with 50 killed processes and 50 simulated power cuts (the VM stopped hard) | Same, plus the industrial PC and server loads on larger VMs | Lateness 99th percentile under 5 %; update under 15 min; every stop ends in a correct continue or fresh start and an intact store |
| v0.5 Agents | Agents and 10 workspace sessions on top of the full load. The generated graph’s memory (AIO-205) | Same | Lateness 99th percentile moves by under one percentage point; the edge default for the graph path decided |
| v0.6 First release | Every budget for 30 days at the edge design load on the edge box; 7 days at the industrial PC and server loads; 7 days on a 4 GB floor box. The rows only real hardware shows: flash wear and life estimate, startup from power on with eMMC, Cortex-A76 frame timing, heat at 50 °C, 200 real power cuts | The reference boxes chosen with the pilot (AIO-21), and VMs for the server class | All rows green; flash life estimate implies at least 10 years; the board measurement pass (AIO-200) closed |

A failed row is a finding, like a failed library vector: the budget is not loosened to pass. Either the node changes, or the budget changes by an owner decision with the run attached.

**Boundary runs in containers and cloud VMs** (owner, 19 December). Besides the pass-or-fail runs above, the bench raises load step by step until a budget breaks, to find where each class’s limit really is. These runs need no box: locally in Docker with the container held to a class’s cores and memory, and on cloud virtual machines (Arm VMs for the edge rows, small x86 for the industrial PC, larger ones for the server class and long soaks). They prove memory, processor, scan lateness, history throughput and read times. They cannot prove flash wear, eMMC startup time, Cortex-A76 timing or heat, which need the edge box itself.

**An interim edge stand-in.** The owner has an 8 GB Raspberry Pi board in storage. Booted from an SSD or eMMC module, never a microSD card, it joins the v0.2 to v0.5 runs for what a VM cannot show: Arm frame timing on a small core, startup on real hardware, and heat. A Pi 5 has the Compute Module 5’s chip, so its timing carries over; a Pi 4 is slower, which makes it a conservative stand-in. Device-level flash wear still waits for the v0.6 boxes.

## Owner questions

Three choices are the owner’s. Each goes to the owner as a card, one at a time, with the recommendation first.

| # | Question | Recommended | Other options | Answer |
| --- | --- | --- | --- | --- |
| 1 | How large a site must the edge class carry at the first release? | 5,000 points and 100 devices; parity with the studied BMS controller (10,000 and 200) as a later aim once snapshots and child copies shrink | 10,000 and 200 now; 2,500 and 50 | Decided 19 December 2026: 5,000 points and 100 devices, as recommended |
| 2 | How should instance snapshots be stored, given they are about 100 times larger than assumed? | Two tiers: memory at the accepted cadence for process restarts, flash at every orderly stop and at the slowest cadence the write budget allows | Keep flash snapshots at the accepted cadence and require industrial PC storage; hold sequences back until engine #1261 lands | Decided 19 December 2026: two tiers, as recommended |
| 3 | When should the bench get its reference boxes? | At v0.2: one RevPi Connect 5 (8 GB, 64 GB), one 4 GB Compute Module 5 floor board, one Intel N150 industrial PC, about $1,800 in all. The server class runs as a virtual machine | At v0.6 with the pilot hardware (AIO-21); measure only on GitHub’s arm64 runners, which are server cores with no eMMC | Decided 19 December 2026: wait for AIO-21 at v0.6, not as recommended. Until then the bench runs in capped containers and cloud VMs |

The bench stays simulation only for the field (decided 19 December). Question 3 was about the computer the node runs on. With the boxes at v0.6, every row that a container or VM can show is proven from v0.2, and the risk carried to v0.6 is the rows only the edge box shows: device-level flash wear, eMMC startup, Cortex-A76 timing and heat. Logical bytes written a day are still counted from v0.2, so the snapshot and hot-store fixes are checked early.

## What was checked and what was not

Checked on 19 December 2026: the engine’s byte and time figures (`docs/benchmarks.md`, engine development at 377524cf); the size of every fault-rule graph (library development at 37b6f1f); engine issues #1261 and #1262 are open with no milestone; the hardware facts in the first table, from the pages below; the frame timing rules from the engine agent’s update of 19 December, relayed by the owner.

Not checked: any time on Arm or Intel N150; memory per fault rule or per terminal-unit sequence (interpolated); Oxigraph memory; SQLite write amplification (arithmetic only); whether Compute Module 5 eMMC supports a pSLC mode, and its rated write volume (none is published); the OnLogic CL260’s memory ceiling; industrial NVMe rated write volumes; any server price.

### Sources

- [Raspberry Pi Compute Module 5 product page](https://www.raspberrypi.com/products/compute-module-5/) and [product brief](https://pip-assets.raspberrypi.com/categories/944-raspberry-pi-compute-module-5/documents/RP-008181-DS-10-cm5-product-brief.pdf): cores, memory and eMMC options, −20 to 85 °C, production to January 2036, list prices
- [Tom’s Hardware CM5 review](https://www.tomshardware.com/raspberry-pi/raspberry-pi-compute-module-5-review): eMMC read 343 MB/s, write 106 MB/s, 2.65 W idle, 6.7 W under load, boot about 18 s
- [Raspberry Pi white paper on MLC to TLC flash](https://pip-assets.raspberrypi.com/categories/1261-transitioning/documents/RP-010155-WP-2-Transitioning%20from%20MLC%20to%20TLC%20flash%20memory%20on%20Raspberry%20Pi%20Compute%20Modules.pdf) and [PCN 52, CM5 eMMC sources](https://pip-assets.raspberrypi.com/categories/1323-pcn/documents/RP-010100-PC-2-PCN%2052_%20CM5%20Alternative%20sources%20of%20eMMC.pdf): TLC 1,000 to 3,000 erase cycles, a TLC 64 GB part from 1 June 2026
- [congatec AN50, eMMC lifetime](https://www.congatec.com/fileadmin/user_upload/Documents/Application_Notes/AN50_eMMC_Lifetime.pdf): the endurance formula, write amplification 8 to 20, the life estimate registers
- [RevPi Connect 5 documentation](https://revolutionpi.com/documentation/revpi-connect-5) and [RS listing](https://uk.rs-online.com/web/p/ipc-industrial-computers/0428432): CM5, TPM 2.0, 24 V, −25 to 60 °C, about £623
- [OnLogic CL260 at CNX Software](https://www.cnx-software.com/2026/01/21/onlogic-cl260-fanless-intel-n150-n250-industrial-mini-pc-offers-rs232-rs485-terminal-block-12-24v-dc-input/): Intel N150, 8 GB, NVMe, TPM 2.0, 0 to 50 °C, from $641
- [Tridium JACE 9000 data sheet](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/jace/2023-0004-JACE9000-DataSheet.pdf) and [Lynxspring PC-9000 data sheet](https://www.lynxspring.com/wp-content/uploads/2024/06/JENEsys-PC-9000-Data-Sheet.pdf): i.MX 8M Plus at 1.6 GHz, 2 GB, 8 GB eMMC, licences up to 200 devices and 10,000 points
