# Kelva site node: runtime host design note

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Design note for AIO-7. Accepted by the owner on 2026-12-19 as the baseline for the control runtime. Design only: nothing was built, compiled or measured for it. Engine facts were read in `open-control-engine` at commit `a6f44d6f` (development, 0.13.0). Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

## Summary and recommendation

The engine is a library that turns one complete set of inputs into one set of outputs, and nothing else. It has no clock, no threads, no storage and no fail-safe. The runtime host is the part of the Kelva site node that supplies all of that: it decides when each program runs, what it is fed, where its results go, and what happens when something is lost. It is the nearest thing in Kelva to the control engine inside a building management system (BMS).

The recommended design, in eight points:

1. **One instance per deployment.** Every deployed sequence, every fault rule on every piece of equipment and every shadow copy is one engine instance with its own state. All three kinds run on the same mechanism and differ only in where their outputs go.
2. **A few scan threads, not one thread per instance.** Instances run on a small fixed set of plain operating system threads that never wait on a network or a disk. Each instance belongs to one thread for its whole life. A site with two thousand fault rule instances needs one or two such threads, not two thousand. This departs from the wording of the platform outline; the owner decided it on 2026-12-19.
3. **The host pulls, nothing is pushed in.** At the start of each frame the host copies its bound inputs from the point table, checks their quality and age, converts units, and only then calls the engine. It never calls a driver.
4. **Hold is the only reaction the host chooses by itself.** If an input is not good enough and the binding does not name a substitute, the host does not run the frame. It never invents a value (the placeholder of the two daily rules is the one exception, and those rules never judge on it). A held sequence stops renewing its claims, and command authority’s per-point setting decides what the equipment does.
5. **Time is counted, not read.** Each instance has its own time, which starts at zero and is counted in whole periods on the monotonic clock. Neither a step of the wall clock nor an outage reaches a program as elapsed time. Missed frames are never replayed.
6. **Outputs leave as data.** After an accepted frame the outputs go to command authority as lease renewals (active sequence), to the divergence recorder (shadow) or to the fault service (fault rule). A frame is never run twice to retry a delivery.
7. **State is saved and trusted only when fresh.** Engine snapshots are written with a hash and the name of the instance: an active sequence’s to memory on a timer and to flash no more often than a daily write budget allows, a fault rule’s only at an orderly stop. After a restart an instance continues from its snapshot only if the gap is short, and its timers stand still over the gap. Otherwise it starts fresh and says so.
8. **A fault stays inside its instance.** A refused frame, a numeric fault or a panic holds, rebuilds or parks one instance. Only a scan thread that hangs, or panics in what its instances share, takes the process down, and it is started again.

The engine already offers almost everything this needs. The note asks it for four small things, listed near the end, two of which are already open issues.

## Decisions this note respects, and its scope

| Decision (date) | What it means here |
| --- | --- |
| The host is built fresh in the platform repository, on the engine’s public API (2026-12-18) | It is the crate `kelva-runtime`. It is not the engine’s planned `oce-host` reference host, and it does not start from an earlier private prototype |
| One Rust binary; drivers are tokio tasks; the engine runs on synchronous threads (platform outline) | The scan threads share a process with the drivers, the point table and command authority |
| The runtime never calls a driver; outputs are leased claims (AIO-15, AIO-31) | The whole output side of this note is one hand-over to command authority |
| A sequence commands equipment only after evidence, a shadow run and promotion by a person (2026-12-19) | Shadow and active are two modes of one running instance, so promotion keeps warm state |
| Tuning makes a new revision; no live parameter edits (2026-12-19) | The host never calls the engine’s parameter edit path on a running instance |
| On failure the node holds and lets claims lapse; a person rolls back (2026-12-19) | The host has no automatic rollback and no automatic safe value of its own |
| Two stop switches (2026-12-19) | Under the all-automation stop, instances keep evaluating and their outputs are withheld |
| First release supervises existing field controllers | Frame periods are one second and slower. Nothing here is hard real time |

Out of scope: how a point is bound and polled (AIO-8), how a claim is arbitrated and written (AIO-15), the deployment lifecycle and its records (AIO-31), how fault results become alarms (AIO-16, AIO-10), and the choice of reference hardware (AIO-21).

## Process and thread model

### One process

The site node is one process. AIO-7 asks whether there should be one host per site, one per controller, or both. The answer for the first release is one per site node. The same binary can later run on a smaller box beside one air handler, because nothing in the design assumes a size; that is a packaging question for the hardware horizon, not a second design.

The process is started and restarted by the operating system’s service manager (systemd on Linux), which also runs a watchdog: the node must report in every few seconds or it is killed and started again. Command authority already relies on this fast restart for its start-up sweep. Since 2026-12-20 the node's supervisor sends that report only while every core part, the scan threads among them, shows progress; the supervision note ([`supervision-recovery.md`](supervision-recovery.md)) has the chain and the failure classes.

### Threads

| Thread | Count | What runs there | May it block |
| --- | --- | --- | --- |
| Async workers (tokio), in two runtimes | Core: 2. Services: the remaining cores, at least 2 | Core: drivers, collection, command authority, the console socket. Services: the API, alarms, histories, schedules and the other services (supervision note, "Bulkheads") | On the network, yes |
| Scan threads | 1 by default, more by configuration | Engine instances: gate inputs, run the frame, hand off outputs | Never. No network, no disk, no waiting on another thread. The latest-value table’s lock for one point and that of the reports of lost time, each held only to copy or swap one pointer and, by whoever reports, to read the clock, are the two that it may take. The first step in a start that nobody reported adds a third, once: that of those who tell of lost time |
| Loader | 1 | Reading and checking a program, its first engine, restoring a snapshot, the rebuild after a panic | Yes |
| State writer | 1 | Writing snapshots and run records to disk | Yes |
| Watchdog | 1 | Checks that each scan thread is still making progress and reports it to the node's supervisor | No |
| Supervisor | 1 | Looks at every part once a second, sends the watchdog ping, and ends the process on a core fault (supervision note) | No. It takes no lock of a part |

The engine handle can be moved between threads (the engine states and compile-checks that it is `Send + Sync`), so the loader builds an instance and hands it to a scan thread ready to run. Loading a large Guideline 36 controller took 2 to 3 ms on a desktop processor in the engine’s own measurements, and far longer than a frame; keeping it off the scan thread means admitting a deployment never delays a running one.

The loader is a service (supervision note), so its orders outlive its thread: one that was restarted goes on with those that are left. The node's start does not wait for it. A panic while it builds for one instance is caught there and counts as a panic of that instance, except one while a stored state is restored (“Start-up”), so one bad program does not stop it for the others. A program that hangs it is not tried again before the node starts anew: the order that was under way when the thread ended or was given up is not taken again, and its instance is parked (`engine_build_stalled`), with every other one that waits for the same program revision or asks for it later. Instances of that program that have their engine, warming ones too, go on until they need a fresh one: in that frame, a late one included, they are parked with the same reason, and no engine is made on the scan thread, because a program that is known to hang must not reach a core part. One that is held is parked in the frame in which the gate lets it go. The mark belongs to the program revision and is set as soon as the loader’s thread has ended or is given up, before its back-off; the instances share it and wait for nothing to read it. Until the loader is given up, 30 s by default, nobody knows yet, and an engine made on the scan thread in that time can end the process. The next start meets the program in the loader first and marks it if it hangs there. If it does not, this can happen again, and each such end counts as a core fault (design lead, 2026-12-23, AIO-756). The loader marks an order as under way once it has read the program, so a slow disk parks no good rule. Otherwise the next copy of the rule would hang the next loader, and the supervisor parks a service for good after a second thread that hangs at the same time. What a thread that was given up still hands over is dropped.

Engines are made on the scan thread only for a fault rule that starts fresh: in a frame that is not continuous, a late one included, and again in the next frame on time after a late one (“Late and missed frames”). None is made there when the program has hung the loader. Such an engine is made from the seed in that same frame, so the rule starts there and not one period later. The program was checked when it was loaded, so nothing is read or checked but the engine’s output names and types (“One frame”; design lead, 2026-12-23, AIO-663, AIO-689). The bound is 1 ms in a release build on the build machine for the largest rule of the first set, with that comparison and the drop of the old engine; the edge class takes about five times as long; and when every rule of one scan thread starts fresh after a gap of the whole network, the sum, on the edge class, stays inside a quarter of the shortest period among them. AIO-663 measures it. If it does not hold, the loader keeps one spare engine for each instance, at about 20 KB for a median rule, and a rule with a second gap before its new spare is ready answers that it is loading. The figure is looked at again at 2,000 rules (AIO-400) and before sequences share the thread (v0.10).

### Why not one thread per instance

The platform outline says the engine runs on a dedicated synchronous thread per instance. Read literally, that is one operating system thread for each deployment. The library has 137 fault rules, and a school with 200 terminal units and a dozen air handlers will run a few thousand instances. The work itself is tiny: the engine’s measurements give about 2.5 microseconds for a 213-block Guideline 36 controller and under 0.2 microseconds for a small graph, per frame, on an Apple M5. Even at ten times that on a small ARM board, two thousand instances at one frame a second use a few percent of one core.

So the threads would not be buying speed. They would cost memory for stacks, thousands of wake-ups a second, and no control over the order in which instances run. What the outline’s wording protects is real and is kept: the engine never runs inside the async runtime, an instance is never touched by two threads, and a slow instance cannot stall a driver.

| Option | For | Against |
| --- | --- | --- |
| A few scan threads, each instance pinned to one (recommended) | Bounded memory, predictable order, one place to measure load, simple watchdog | A panic or overrun in one instance delays its neighbours on that thread for that frame |
| One thread per instance | Strongest isolation between instances | Thousands of threads on a small board; load is hard to bound; no gain in throughput |
| Run frames on the async workers | No extra threads | A long frame stalls drivers; breaks the engine’s synchronous posture; rejected |
| A separate process for the runtime | A runtime crash cannot take the drivers down | Two programs to install and keep in step, and every input and output crosses a process boundary; against the one-binary decision |

Instances are assigned to a scan thread by equipment, so all the instances for one air handler run on the same thread in a fixed order. The first instance of an equipment goes to the thread with the fewest frames a second, and to the lowest number when two are equal; an instance stays on its thread for life. The measured cost of a frame replaces the count with the processor budget (AIO-197).

### Languages

The host is Rust, on tokio where it waits and on plain threads where it computes. Python and TypeScript do not run inside the host. Python reaches it as a client of the node’s API, for notebooks and tools. TypeScript is the web workspace.

## Instance lifecycle and scheduling

### What an instance is

An instance is one engine with its own state, built from one program revision (keyed by the SHA-256 of its CXF source, AIO-17) and one binding revision (a minted bn\_ id, immutable, holding the whole input map) for one piece of equipment, running at one period. The deployment record (AIO-31) owns those facts; the host only runs what a deployment names.

| Kind | Outputs go to | Can command equipment |
| --- | --- | --- |
| Sequence, active | Command authority, as lease renewals | Yes, within its grants |
| Sequence, shadow | The divergence recorder and published points (AIO-194) | No |
| Fault rule | The fault service | No |

Shadow and active are a mode of the same instance. Promotion changes where the outputs go in the same frame boundary, with the state untouched, which is what makes the promoted sequence warm.

### Building instances

A program revision is loaded once. The engine can then turn that load into a seed that hands out fresh, independent engines sharing one validated graph. The host uses this: one load per program revision, one child engine per piece of equipment. Two hundred copies of the same terminal unit rule share the graph and hold only their own state.

The host always uses the engine’s checked execution mode, which is the engine’s default: a numeric fault inside a frame is refused and leaves the previous state intact. Non-finite inputs are refused at the boundary, also the default.

### States

| State | Meaning | Frames run | Claims renewed |
| --- | --- | --- | --- |
| Loading | The loader is building the engine, the first one or the one after a panic, or restoring its snapshot. The input gate counts already, and a gate that panics parks the instance here too: the engine that arrives is dropped then | No | No |
| Warming | Built, waiting for every required input to have been good at least once since the instance started. A substitute does not count, and a rebuild after a panic does not begin this anew | No | No |
| Running | Frames are accepted on schedule | Yes | Yes, if active |
| Holding | A frame is due but the input gate or the engine refused it | No | No |
| Parked | Stopped after a fault that needs a person, after too many holds, by a person, or shed under overload (“Shedding”) | No | No |
| Retired | Removed; engine dropped, interest in its points withdrawn | No | No |

Holding is entered and left automatically, frame by frame. Parked is left only by a person or by a new deployment action; a shed instance comes back by itself (“Shedding”). A parked instance goes on answering in every frame that it is parked, with its reason, and runs nothing. For a fault rule the reasons are `panicked`; `clock_out_of_range`, when the engine's cadence has no place for the frame, or when the instance finds a second step within an hour that nobody reported (“Late and missed frames”); `engine_not_built`, when the engine refuses to be made from a program that was already checked, or its outputs differ from the program’s, which it would do each time; `engine_build_stalled`, when its program hung the loader and the instance needs an engine; and `program_unreadable`, when the stored program, its revision or what stands beside it is damaged, so that what would run has no name that can be read (AIO-282). For these five the state is not stored: in v0.2, before the API has an action for a person, a start of the node is what leaves them (AIO-663). After `program_unreadable` the start needs a store in which the record can be read. Another program revision helps when only the revision or what stands beside it is damaged, and not the program itself. `engine_build_stalled` is left only by a start of the node or by a deployment of another program revision; the same revision parks again at once (AIO-756). A sequence that was parked for repeated holds or fresh starts stays parked over a restart, and only a person resumes it. Each change of state is recorded with its reason and is visible through the API, so “why is this sequence not running” always has an answer. These are instance states: runtime facts, never published. The deployment mode (shadow, active, retired) is configured and changes only through a published revision (AIO-31, AIO-17). A site model change edits neither: fault rules and shadows run on, flagged, and the publisher chooses hold or run for each active sequence (owner decision on AIO-9).

Warming has a time limit, by default five minutes. An instance that cannot gather its inputs in that time is reported as unable to start and keeps trying; it does not run on partial data. So that a slow poll class does not use up the limit, the drivers read every bound input once at start, ahead of its poll class, active sequences’ inputs first. The sweep stays inside each network’s request budget, on MS/TP as on IP (AIO-397; performance budget, finding 4).

### Scheduling

Each instance has a period from a closed set: 1, 2, 5, 10, 15, 30 or 60 seconds. Fault rule deployments may also run at 150, 180 or 300 seconds, the ticks some library rules are verified at (amendment agreed with the fault detection note, AIO-16); sequences keep the original set. Nothing faster than one second in the first release. The period is part of the deployment, because it is part of the evidence: a fault rule’s vectors were verified at a stated clock step, and several block classes behave differently at another step. A sequence will usually run at 1 to 5 seconds and a fault rule at the step its bundle was verified at.

Each scan thread keeps a list of what is due, ordered by time. Instances with the same period are spread across the period by a fixed offset derived from the instance’s identity, in whole milliseconds, so a thousand 60-second rules do not all run in the same millisecond (AIO-462). The offset is stored in the run record, so a replay uses the same one.

Instances do not call each other. If one sequence needs another’s result, that result is a point, and it arrives one frame later. That keeps every instance independently testable and replayable.

### Replacing a program while running

There is no in-place edit. A new revision is a new instance, loaded beside the old one and warmed in shadow. The engine’s own parameter edit path is a full restart of state, so the host never uses it on a running instance. Hand-over between revisions is the deployment note’s procedure; the host’s part is that both instances exist at once and the switch of output destination happens between two frames.

## Frame timing

### One frame

1. The instance comes due on its scan thread.
2. **Gate.** The host copies the instance’s bound inputs from the point table, applies the binding’s conversions and checks (next section), and fills in the inputs it supplies itself.
3. **Run.** If the gate passes, the host calls the engine once with the frame’s time and the full set of values. The engine either accepts the frame, giving outputs and any warnings, or refuses it and changes nothing.
4. **Hand off.** The outputs, with the deployment, revisions, frame time and frame number, are placed on a bounded queue to their destination. The scan thread does not wait for the receiver.
5. The instance is scheduled for its next frame.

**Positions are proven once per engine.** Each time the host makes an engine for an instance, it compares the engine's output names and types with the program's, in order, and refuses to run it on a difference, naming the outputs. A swap of two outputs of one type would otherwise pass the count and type check of every answer. An engine whose answer the host refused has already advanced, so nothing may read, capture or watch it: the next frame starts a fresh one (design lead, 2026-12-22, AIO-921).

The host uses the engine’s position-indexed entry, which takes inputs as a plain list in a fixed order resolved once at load, and which the engine tests to allocate no memory on an accepted frame. When a person or a deployment asks for a capture, the host switches that instance to the engine’s named entry, which returns a retained receipt and a replay record at the cost of a few allocations per frame.

### The time a program sees

The engine never reads a clock. The host gives each frame a time in seconds, and the engine’s documentation is specific about what that time must look like: it must never go backwards, and each instant must be the nearest representable value to `start + k × period`. A clock made by adding the period each frame drifts enough to make a pulse or a long delay fire a frame late, and a clock taken from real time with a millisecond of jitter makes sampled blocks merge or skip samples.

So the host counts frames, and each instance has its own time (amended 2026-12-19, evening):

- **Where it starts.** Engine time is zero at the first frame of a cold load and of a fresh start. After a restore the first frame is at `L + T`: the time of the last frame in the snapshot plus one period. An outage therefore never counts as elapsed time. The engine’s own documentation warns about this: a restored engine continues its own time, so if the next frame carried wall time, a 15-minute delay that had run for one minute before a 2-hour outage would complete at the first frame after it. Nor may the first frame come much sooner than a period after `L`: see “Gaps”.
- **How it runs.** “Monotonic clock” in this note means the boot clock (`CLOCK_BOOTTIME` on Linux), which the clock port gives. Nobody sets it and it runs through a suspend. Each instance has an origin on that clock: the planned instant of its first frame, never the moment at which a late first frame ran, so that the first frame lands on the time above. The clock finds which frame is due, and the frame carries its planned time: the time of the first frame plus a whole number of periods, found by multiplication and never by adding the period. The program is told exactly that time when the frame runs within a quarter period of it. A clock reading would not do: with stamps up to 0.25 s off, the engine lead saw three of the counter rules (CHW-0009, HP-0002, HW-0001) change their answers, because a frame stamped slightly early misses a sample. The origin of a running engine never moves.
- **Wall time stands beside it.** Wall time is recorded with a frame and never turned into engine time. Each frame record carries the engine time, the frame number, the boot-clock reading and the UTC reading of the clock port. History, the journal, results and the API use the UTC reading, and replay uses the engine time, the instant the program saw. A step in the wall clock, from a time sync or a person, changes the UTC reading and nothing else, with one exception: a forward jump that the monotonic clock did not see is treated as lost time (see below).

No program works out its own date. Admission refuses the two classes that read a date from engine time, `CalendarTime` and `CivilTime` (AIO-89, v0.5.1 Faults, since fault rules are admitted from then). The one exception is eight library rules that count events with `CivilTime`: AHU-0004, CHW-0009, FCU-0001, HP-0002, HW-0001, PMP-0004, RTU-0001 and TOWER-0003, called the eight counter rules below. They are admitted until the library replaces them (library #285). Dates, occupancy and modes reach a program as inputs. A program with another source that counts from a start time (a time table, a pulse, a sample trigger, a ramp or a sine) is flagged at admission, and a named person confirms that its start does not matter. No library rule or routine has one today.

### Late and missed frames

| What happened | What the host does |
| --- | --- |
| The frame ran at most a quarter of a period late | Runs it with its planned time |
| The frame ran later than that, but before the next one was due | Runs it at its measured time, the planned time plus how late it was, because control never stops for timing. It reads not continuous, and the next frame on time reads continuous again (owner, 2026-12-20). A fault rule that is not a daily rule drops its engine, and the run that counts begins at that next frame on a fresh engine, never in the late one. The host never runs a frame before its instant, so a frame is only ever late, never early |
| A frame was missed, or the engine refused one: fault rule | Skips it. The next frame is not continuous, and a fresh instance takes over from it. The daily rules differ: see “Continue or start fresh” |
| A frame was missed, or the gate or the engine refused one: sequence, for less time than its command lease | Skips it in place, in the same engine. The next frame runs with its own due time, so the program sees one longer step, and the frame is not continuous. The sequence still holds its claims, so the equipment stayed as commanded and timers that count real time are right |
| The same for as long as the command lease or longer: sequence | An outage of that instance, because its claims have lapsed: see “Continue or start fresh” |
| The gate held a fault rule | A fresh instance takes over when the gate lets it go. The daily rules are never held. A restored rule that has had no frame yet waits instead (“Start-up”) |
| The node was suspended | The rows above apply: frames were missed, and the length decides |
| The node restarted, or the instance is rebuilt after a panic | An outage from the first instant, because the engine is gone |

Missed frames are never replayed. The engine’s documentation says the same in its own words: supply the next real observation on the same time base and do not insert catch-up frames. Nor is an outage stepped over, because a timer or an integrator would take the whole gap in one step. For a sequence, an outage begins when its claims have lapsed. That is when the boot-clock time since the last accepted frame whose batch command authority took, plus any confirmed loss since then, reaches the command lease. The loss counts because it has shortened the lease as well: with a lease of 10 s and a confirmed pause of 30 s the claims are gone, though the boot clock saw nothing. The lease decides even where a deployment’s continuation limit is shorter. A shadow sequence has no claims. It uses the length that the lease would have, from its last accepted frame, so that it behaves as the active one. The gap that the continuation limit is held against always runs from the last accepted frame (see below). A sequence’s timers stand still over it, and a fault rule starts fresh.

**Frame continuity** is an ordinary Boolean input, true when no scheduled frame was missed since the previous one. The engine’s owner has already decided that a host supplies it (engine issue #1239). Programs that care, such as a fault rule counting over a window, declare the input; programs that do not are unaffected. The host computes it for every instance, because the rules above need it too (AIO-195). A missed frame makes the next frame not continuous. The first frame of a fresh engine is not a missed frame: it reads continuous if it runs within a quarter period of its planned tick. Only the first frame after a restore reads not continuous by construction. This is also what the engine’s cadence document says of a tracker’s first frame. The rules:

- Each instance has one cadence tracker, with a quarter of the period as its tolerance. It is new in every process and after every restore or fresh start, and it is never saved.
- An input whose stale-after time is longer than the rule’s period has a maximum-gap check of its own. That time is the shorter of the point’s own and the binding’s `max_age`, and it is the gap. So the host need not know how the driver collects the point: for every other input each frame asks for a sample younger than a period already (design lead, 2026-12-23, AIO-692). A frame is continuous only when the tracker and every such check say so. A sighting is an accepted sample with a value. It carries the time at which the sample arrived, as a time of the run, or the time of the first frame that reads it when that is earlier, because a later one would count as a clock step (design lead, 2026-12-23, AIO-692). A frame that ran past its next instant tells it no later than the last instant that had come by then: the next frame, which is on time, has the time of that instant, and a later sighting would count as a clock step. Against the reports of lost time the true arrival counts, never this earlier time. So the check measures the silence itself. With the time of the frame, readings just after 0 s and at 19.9 s under frames of 5 s would look 15 s apart. What a frame ran after its planned time can still be missing from a silence: at most a quarter of a period, and usually milliseconds. A slow answer before the silence and a quick one after it hide up to one request timeout more.
- **A new run takes nothing over from the one before.** The reading that its first frame uses is the first sighting of each check, at the time it arrived and so usually before the run began. Every check has it before the first verdict is asked for, unless that frame runs on an approved substitute; the check then reads false until a reading comes. Without that first sighting a rule with two or more such inputs would never recover: their samples never arrive in one frame, so each fresh start would cause the next. That the time comes from the node's own copy of the sample departs from the engine’s guide on purpose. The guide names the tracker before as the only source of a seed, because a host may not know of a step that the tracker found (design lead, 2026-12-23, AIO-692). Here a tracker finds no such step: frames and arrivals are on the boot clock, which never goes back and runs through a suspend, and no sighting is later than its frame. All that it finds by itself is a silence, and the reading that ended the silence is the last sighting of the old run and the first of the new one alike. Every other loss is reported, and only a reading that arrived after the last report of lost time or of a lapse counts (“After such a report”, below), in a new run as in an old one. A pause by the hypervisor stops the boot clock as well, and no tracker sees it, old or new. Take a sample at 0, a pause of 16 s, and a new run whose second frame is 48 s after the sample by the clock and 64 s in truth. Once the pause is reported, the rule waits for a newer reading. Until then the frame reads continuous under a gap of a minute (“Lost time”, “Until the correction”). After a restart of the process, in the same boot or not, the point table is empty, so every input is read again or subscribed to before a first frame can run, and that reading counts. A read time saved with the snapshot would not do: nobody watched the input in between.
- **What this depends on** (from the engine lead's check of the rule, 2026-12-23). Every sighting is held against the reports before the tracker gets it, not only the first, because a tracker keeps no time of a report and takes a late reading from before one. A reading that arrived at the very time of the report is too old. A frame hears the reports after it has copied its inputs and before it uses one, the first frame of a run too. So a report from before the end of the copy is held against every reading in it, and a later one breaks the next frame. What an instance knows when it is made is noted before its first copy. Whoever reports gives no time: the call reads the boot clock itself, while it holds the lock under which the frames hear the reports. No shortcut passes by that lock, such as a counter that is read without it. The schedule of its gap checks starts at the run's own first frame, not at an earlier planned one, because a first sighting later than the start by more than the gap reads as a lapse. A sign of life without a value, such as an accepted renewal of a subscription, is no sighting and makes no value younger.
- **A step that nobody reported.** When a verdict gives a clock step that no report which the instance has heard since its last accepted frame explains, or is refused because time ran backwards (`Regression`), something above no longer holds. The instance logs an error and starts fresh with `clock_step` when its inputs have been read again. The first such step in a start of the process is also reported to the whole node. Later ones are not, because a fault in one instance must not start every rule fresh again and again: some need two hours without a break before they answer. A second one found by the same instance within an hour parks it as `clock_out_of_range`, counted as panics are but apart from them. The instance gets new trackers when it finds one, as after a panic, so each step counts once (design lead, 2026-12-23, AIO-692).
- An input that is read more often than its rule runs has readings that no frame uses, so two sightings can be further apart than any silence was. The rule then starts fresh for one missed read, which errs on the safe side: with frames of 60 s, a read every 30 s and a stale-after of 90 s, in about a quarter of the cases in a small model. From v0.3 the point table decides (AIO-1145; the rule in this form: design lead, 2026-12-27). It keeps for each point the moment until which its last good value counted, and the arrival of the good value that ended its last silence. A bad value and a down mark move neither (the [driver binding note](driver-binding.md), “Staleness”). A silence is over when a good value arrives at that moment or later; the first good value of a point, the first after it was enabled and the first after its value was taken away end one too, and a refused value ends none. A frame whose reading is newer than the one that the last accepted frame of the run used is not continuous, with `input_gap`, when a silence ended after that earlier reading arrived. A new run compares from its second frame on.
  - **Which inputs it holds for is decided anew at each frame.** An input's limit is the shorter of the point's stale-after at that moment and the binding's `max_age`. The rule holds when that limit is longer than the period at this frame, or was so at the last accepted one. So a change of the refresh needs no new instance. The age of a reading comes from the same moments in the table.
  - **An input whose binding names a `max_age`** has this rule and, where that `max_age` is longer than the period, beside it the check by its readings against it, with the breaks that no silence caused, because the table knows only the point's own time.
  - **Another thing under the same point.** A frame whose point has another object, property, device, unit or scale than at the last accepted one is not continuous, whatever its limit is ([driver-binding.md](driver-binding.md), “What a statement is about, and when it ends”).
  - **Lost time and a lapse** are heard before this rule is asked, as below, and break the run by themselves.
  - Tried in a model with 264,900 pairs of frames, with changes of the refresh, bad values, points that are disabled for a while or get another object, and limits at the binding on both sides of the period. The rule missed none of the 949 breaks that it owed and broke no run without a reason. It missed 86 with the inputs chosen once at the binding, as v0.2 does it, 78 when only the limit of this frame counts, 26 with a table that lets a bad value move the moment, and 283 without the rule for another object. With the check by the readings also where the `max_age` is not above the period, 18,800 runs broke without a reason.
- The host reports to the trackers what they cannot see: a clock step when time was lost, a missed poll before every frame that a sequence runs on an approved substitute, and a lapsed subscription when the driver’s health says so. After such a report an input that it concerns counts only with a reading that was read after it (“Read again”, below), whether or not it has a check of its own: a step concerns every input, a lapse those that read the point. The node keeps the time of the last step and of the last lapse of each point, not the instance, so an instance that is made later is held to them too. Until AIO-405 the node knows only when a reading arrived, and that time counts: the true arrival, not the one cut to a frame's time. A sighting keeps the arrival after AIO-405 too, because the gate measures the age from it. Until there is such a reading the frame is held. A frame that has already heard the reports goes on, and the next one takes this one. A run that a silent input or a lapse broke says `input_gap` as the reason for which it began, also when it waited for the new reading. When more than one reason holds, `panicked` comes first, then `clock_step`, then `input_gap` (design lead, 2026-12-23, AIO-692). Because a rule would otherwise wait for a value that seldom changes, the driver reads every subscribed point again after a step forward (AIO-455).
- A held frame is not run, so the next verdict finds the empty place by itself.
- Every frame that the engine accepted is reported to its tracker as accepted, a late one included. To make the next frame read not continuous, the host reports a break with the cause “other”; it never leaves out an accept for that. A tracker is never copied: a copy put back would be a saved tracker.
- Every break reported to a tracker goes into the journal with its cause and time, once for a report and not for each instance, and so does every fresh start and every restore of an instance, from v0.1 on; for a fault rule the first event of the run says it (“Start-up”), so a run that never has an accepted frame leaves no record of its start. Replay needs them to compute the same verdicts, and they cannot be added to an old recording later.

The rule comes from the engine’s crate `oce-cadence` (engine pull request #1282): one `FrameContinuity` per schedule, built from `Schedule::Cadence` or `Schedule::MaxGap` (`MaxGap::reported(start, gap)` for an input); each frame reads `EngineMarks::new(Engine::last_frame_time())`, takes `verdict(time, marks)` (or the total `flag`), and after the engine accepts the frame calls `accept` with the verdict’s `Token`; a refused frame gets no `accept`. Breaks are reported with `report(Break::…)`: `MissedPoll`, `LapsedSubscription`, `Restore`, `Reanchor`, `ClockStep`, `Refused` and `Other`. Sightings go in with `sighted(time)` and come out with `last_sighting()`. A verdict’s `Reason` is `Continuous`, `Pending`, `Missed` or `Unplaced`; errors are `ContinuityError`. The engine’s host responsibilities document, “Frame continuity is host-computed”, is the reference, except for where the first sighting of a new run comes from (above).

**Gaps** run from the last accepted frame to the first frame that the instance would run next. After a restart the last accepted frame is the one in the snapshot, which after a crash can be older than the last that really ran. The loader checks the limit, and the instance checks it again at that first frame: when warming took so long that the frame falls outside the limit, the saved state is dropped and the instance starts fresh. Within one boot the boot clock measures them, which nobody sets and which keeps counting while the operating system is suspended; a suspended machine is seen as a gap and not as an instant. A confirmed loss since the last accepted frame is added there, because the boot clock did not count it. A possible loss adds nothing, because its size is unknown; what it means for a restored fault rule is below. Across a reboot UTC measures them, and only if the clock was trusted at both ends. Nothing is added there: the time between two trusted UTC readings has the loss in it already (design lead, 2026-12-23, AIO-683). Otherwise the gap is unknown, and the instance starts fresh. A clock that reads earlier than it did at the last accepted frame measures nothing either, trusted or not: the gap is unknown, never zero, and the instance starts fresh. What counts is the reading at the moment of the check, not the time of the frame that comes next: a clock 3 s behind with a frame due in 10 s gives no gap of 7 s. The check at the first frame reads after that frame’s copy, and the snapshot holds a reading from before its frame’s copy, so a thread that is held up in either frame lengthens the gap and never shortens it. A clock that is behind is an ordinary case on a box without a time server, whose chip can lose time ([units-locale-time.md](units-locale-time.md), “Clock trust and steps”). There a gap can also read short, by as much as the chip fell behind.

**An instant that comes too soon is left out** (design lead, 2026-12-24, AIO-685). The first frame after a restore counts as one period, so it needs about one period behind it. A restored state therefore goes on at no instant that is less than three quarters of a period after its last accepted frame. It goes on at the first later one, and the gap runs to that. A fresh start takes any instant, and so does an instance that runs. What counts is the instant, not the moment at which a late frame runs, because the frame after it is due one period after the instant. An instant that is left out is no frame at all: it has no record and no answer, it does not count as missed or skipped, a daily rule has missed no slot by it, and the instance stays in Warming, as it does while it waits for an input. A fault rule meets this only after a reboot. Within one boot the instants keep their places, and its state is kept only from a frame on time. After a reboot the boot clock begins again and the instants lie elsewhere. Take a rule with a period of 300 s:

| First instant after the last frame | What happens |
| --- | --- |
| 40 s | Left out. The next one is at 340 s, inside the limit of 375 s, so the rule goes on there |
| 100 s | Left out. The next one is at 400 s, which is too long, so the rule starts fresh, and does so at 100 s already |
| 230 s | Taken |

Without this the rule would count 300 s where 40 s went by, and a delay would end up to a period early, once for each such reboot. The price is that such a rule can start fresh although no reading was missed. When the node is back within 225 s of the last frame after a reboot, about half of the rules with a period of 300 s go on and half start fresh, by where their instants lie. That errs on the safe side.

**Lost time before the first accepted frame of a restored fault rule** (design lead, 2026-12-24, AIO-685). A confirmed loss is added to the gap, as above. For any other, nobody can show that no reading was missed, so the state is dropped with `gap_unknown`; that holds for the daily rules too, though one that runs would go on. The decision finds such a loss without any report. In the same boot it holds the two clocks of the snapshot’s last frame against the two of now, at the loader and again at the first frame. When the time of day has gone forward further than the boot clock and the confirmed losses together, by more than the limit under “Lost time” below, time may have been lost since that frame. So a step between two processes counts as well, which no report tells the new one. Across a reboot trusted UTC measures the gap and has the loss in it. A lapsed subscription only makes its input wait for a new reading.

**Lost time.** A hypervisor can pause a virtual machine, and then no clock inside it counts: after an hour’s pause every age would read a few seconds. The node finds such a pause when the wall clock is corrected. The clock port compares how far the two clocks moved. When wall time went forward by more than a limit that the boot clock did not see, time may have been lost. The limit is a site setting, 2 seconds by default. A person who sets the clock forward triggers it too, which errs on the safe side. A step back is not lost time; the existing clock event covers it (decided 2026-12-19, AIO-361; built in AIO-405). There are two degrees:

| Degree | When | What follows |
| --- | --- | --- |
| Possible | Every such step, whether the clock is trusted or not | Every latest value is stale until it is read again. A clock step is reported to every frame tracker, so the next frame is not continuous. No lease is shortened |
| Confirmed | The step lies between two readings of both clocks in the same boot, both taken while the clock was synchronised | The same, and also: every lease and timed override loses that amount of the time it has left, down to zero; alarm delays start again from the next read; the journal records a clock event with the amount. A sequence starts fresh when the loss is longer than its continuation limit |

- **The synchronised pair.** The clock trust gate (AIO-83) keeps the newest pair of readings that it took while the clock was synchronised, and drops it at boot. At the next synchronisation the new pair is compared with the kept one. So a pause that is found only later is still confirmed. Trust alone is not enough: a battery-backed clock that is an hour slow is trusted, and the first sync would take that hour off every lease.
- **After a boot** there is no synchronised pair yet. The first time sync may jump, on a board without a battery-backed clock by months or years, and that is possible lost time only: no lease and no override ends. The journal records “clock set at first sync”.
- **Read again** means read after the loss was reported. A sample that was read before the loss and arrives after it does not count, however young its age looks on the boot clock. For that the driver says when it asked, which AIO-405 builds; until then the time of arrival counts, which differs by one request timeout at most. The age of a value from before the loss is unknown, so the value is not usable, and a last good value that a binding put in its place ends as well.
- **Engine time does not jump,** because the boot clock did not count the pause.
- **Until the correction** nothing inside the machine can tell that time was lost, and values can look fresher than they are. That window is the risk that remains, so the correction has to come fast (next paragraph). From the moment a loss is confirmed, no lease runs longer than it was granted.

**A virtual machine must be able to tell.** A pause is found only if something corrects the guest’s wall clock afterwards. On a virtual machine the install profile adds a time reference from the host (the KVM clock `ptp_kvm` as a chrony `refclock`, or the hypervisor’s guest time service) and lets chrony step the clock at any time (`makestep 1 -1`; AIO-406). The node checks for that profile when it starts on a virtual machine, every 60 s while it runs, and at once after any lost time, because a virtual machine can move to another host and someone can change the time service. The check is local: the time service reports the host’s reference as selected and synchronised. After a failed check the profile counts as proven again only after 10 minutes of passing checks, so that a reference that comes and goes does not switch writes on and off. The wall clock should be corrected within 30 seconds of the resume. That figure is proposed and is the bound AIO-406 tests against; how chrony behaves after a resume has not been measured. Without a proven profile the node refuses automation writes, raises a High node alarm, and shows the clock as unproven. Automation here is every level except a person’s: Demand, Agent, Request, Sequence and Schedule. New claims and renewals are refused; a release or an expiry always goes ahead. Reading goes on, and so do a person’s writes. “Unproven” stands beside the clock trust state and does not change it: a clock can be trusted, because it is synchronised, and still be unproven. A site setting lifts the refusal only with a named approver, and that is journaled (decided 2026-12-19, owner).

## How the host consumes driver values

### The boundary with the driver layer

Worked out with the driver binding thread (AIO-8) through the coordinator on 2026-12-19. Points 1 to 4 and 6 are its proposal, accepted here; points 5, 8 and the refusal in 7 are additions from this note, which that thread accepted. Its draft is the [driver binding note](driver-binding.md).

1. The host never calls a driver and never subscribes to one. Drivers push samples into one in-memory point table; the host reads that table.
2. At the start of each frame the host takes a copy of the instance’s bound inputs: value, quality (ok, stale, bad, down, disabled, never read, with the cause of bad beside it), device status flags kept apart from quality, and age on the monotonic clock. Nothing is pushed into a scan thread, so a burst of change-of-value traffic cannot back up into the engine.
3. The driver layer decides when a point is stale, from a stale-after tied to how the point is refreshed. The host decides what a program sees for an input that is not ok. The driver layer never substitutes a value.
4. Values stay in the point’s own unit. The binding carries the conversion to the input’s unit, from a closed list, and the host applies it at the copy. A kind or unit mismatch is refused when the binding is made, not at run time.
5. A binding may set a stricter maximum age for one program input than the point’s own stale-after. It can tighten and never loosen.
6. A binding names a stable point id, never a protocol address. A replaced device suspends its bindings until a person confirms or the known device is back; to the host a suspended binding is an input that is not ok.
7. The host states the freshness each input needs. The driver layer maps that to change-of-value or a poll class, and refuses at binding time if no class can meet it. The host sets no poll intervals.
8. No atomic read across points is promised. A coherent frame means every input is inside its age limit when the frame starts.
9. History reads the sample stream directly, never through the host.

The frame period is independent of the poll rate. A one-second frame between two ten-second polls sees the held sample, which is correct as long as the sample is inside its age limit.

### The input gate

The engine requires every input on every frame and fills no gaps: no hold-last, no default. It also says plainly that a complete frame is not evidence of sensor quality, and that staleness, plausibility and the reaction to a bad value are the host’s job. The gate is where the host does that job.

For each input, in order:

1. Quality is ok and the age is inside the limit.
2. The device does not report a fault for the point. A binding may pass this one flag for this one input (below). Where the binding says so, the device also does not report the point out of service.
3. The value converts to the input’s type and unit.
4. The value is finite and inside the binding’s plausible range. The binding range may narrow the point’s range and never widen it.

An input that fails gets the reaction its binding names:

| Reaction | What the program sees | When to use it |
| --- | --- | --- |
| Hold (default) | Nothing. The frame is not run | Any input the program cannot do without |
| Last good value | The last value that passed the gate, for a stated longer limit, after which it becomes Hold | Slow signals, such as outdoor air temperature from a weather point |
| Fallback value | A value set in the binding and approved with it | Inputs with a safe conservative reading, such as occupancy treated as occupied |

By default only the device’s fault flag fails the gate. Out of service, overridden and in alarm pass. Every flag on an input is recorded with the frame, and a frame that ran with an out of service input carries that mark, to the fault service or to the deployment’s status. Two settings on each input change the default:

- `device_fault = pass`, with a reason and who approved it, as for a fallback value: a person, by id and name, or the node file, by its digest, where the pass is written there (AIO-282). It is meant for a fault rule whose job is to judge that sensor, and for a device that flags a point for a reason that does not touch its value. A sequence’s binding may set it too: without it a person’s only other tool would be a constant fallback, which is worse. A sequence’s frame then carries the mark “device-faulted input”, shown on the deployment’s status beside out of service. The approver is stored with the binding revision (AIO-282). A fault rule’s answer needs no such mark, because passing the flag is part of its binding.
- `out_of_service = hold`, for an input that must not be forced.

An input held for a flag gives the frame the reason “input held” and the cause “device reports fault” or “device reports out of service”. When both flags are set, the fault flag decides. A flag that the node does not know passes. Its raw value is recorded, and the first sighting of each point and value is journaled, so that a driver mapping can be added. An unknown flag never clears a known fault flag. A flag never changes the point’s quality: quality is the node’s judgement, the flag is the device’s statement, and the gate is what reads it.

Every substitution is counted, recorded with the frame, and shown on the instance. Where the program declares a quality input for a signal, the host sets it, so the program itself can react. A plausible value that the sensor never reported is exactly what the engine’s refusal exists to prevent, so the host never substitutes a range limit or a type default. Fault rule inputs take hold only: a binding that names a last good value or a fallback is refused when it is made, because a fault rule cannot judge on a substitute value. The two daily rules get the placeholder that their card defines; see “Continue or start fresh”. This is the one input gate: no other note adds checks of its own. Rate and skew checks are optional binding policy where a routine needs them. History stores quality and device flags as separate fields, and replay, requalification and the shadow divergence report use this gate byte for byte (AIO-55, AIO-62).

### Inputs the host supplies

Some inputs have no building point behind them. The binding marks them as host-provided: frame continuity, per-input quality flags, and the period itself where a program asks for it. They are also written to the point table as published points (AIO-194), so history and the workspace see what the program saw. For a time-to-next-change input, the schedule service publishes the instant of the next change and a beyond-horizon value with quality ok, and the host turns the instant into seconds at frame time; a sequence never holds over a long holiday for want of a countdown (AIO-56).

### The first frame after a start

After the node starts, every point is “never read” until its first sample arrives, or “down” once its device is found not to answer. An instance stays in Warming, and runs no frame, until every required input has passed the gate at least once. Last-good and fallback reactions do not count toward that: a program does not start on substitutes alone.

## Where outputs go

The engine has no write-back and no delivery step. An accepted frame returns its outputs, and from there on they are the host’s. The engine’s documentation adds one rule that shapes everything here: never run a frame again to retry a delivery, because running it again advances state again.

### Active sequences

The boundary with command authority was agreed in the accepted notes (AIO-15, AIO-31) and is not changed here. The host’s side of it:

- After each accepted frame the host sends one batch per instance: the deployment, the program key, the binding revision, the frame’s engine time, number and UTC reading, and each output’s value.
- The batch is what renews the deployment’s leases. Command authority writes to a device only when a value has changed past the point’s deadband and minimum interval.
- The lease is proposed as three periods, and never less than ten seconds, so one late frame does not drop a claim and three missed frames do. This is an unmeasured proposal: the accepted command authority note asks only for a short lease and fixes no length, and the figure is set when both sides are built.
- If the host holds, parks or stops an instance, it sends nothing. The leases run out and each point follows its behaviour on loss, set in command authority. The host does not choose a safe value.
- If the queue to command authority is full, the batch is dropped and counted. That is a missed renewal, which is the safe direction.
- A claim refused for bounds comes back as a deployment fault and is shown on the instance. The instance keeps running; repeated refusals park it. A renewal with the old value, while command authority has not yet taken a new revision, is no refusal ([command-authority.md](command-authority.md), “Standing claims from sequences”). A refused or failed write is a recorded outcome, not a change of deployment state; holding a deployment is a person’s or the host’s act, never the result of one write.

### Shadow sequences

The same batch goes to the divergence recorder instead. Each deployment output, shadow or active, is a published point (AIO-194) whose id survives revisions of the same deployment, so its history is one series and can be trended beside the live values it would have replaced. There is no per-frame receipt: inputs come from history, and full frames are kept only on capture.

### Fault rules

Outputs go to the fault service with the frame time and two marks: not continuous, out of service input. A fault raised on forced data can so be told from one raised on measured data. The mark “substituted input” is for sequences only: it stands on the frame, in the divergence report and in history. Fault outputs never reach command authority.

### Under the stop switches

The agent stop does not concern the host. Under the all-automation stop, instances keep running and their batches are withheld, so state stays warm and the sequence can resume without a fresh start when the switch is cleared.

## State snapshot and restart

### What the engine gives

The engine can hand back the bytes needed to continue a run: every state word, the current values, and the model time. It writes them nowhere. It checks their integrity and refuses bytes written by a different engine version, a different program, or (for programs using fifteen trigonometric and psychrometric classes) a different processor architecture. It does not check where the bytes came from or how old they are; it says that authenticating them and judging their freshness is the host’s job, before the bytes are decoded.

A durable snapshot also needs every stateful block in the program to have a stable authored identity. The host tests this once when a program revision is admitted, by taking a snapshot of the fresh engine. A program that cannot be snapshotted can still run; its deployment is marked “always starts fresh”, and the person promoting it sees that.

### What the host stores

Snapshots are kept in two tiers, both written by the state writer thread (decided 2026-12-19, AIO-393):

| Tier | Where | Written | Survives |
| --- | --- | --- | --- |
| Memory | A file system in memory, in a directory under `/run/kelva` that only the node can read | For sequences only, as the table below says | A restart of the process, not of the machine |
| Flash | The node store, the one SQLite file the node’s crates share | At every orderly stop, and for active sequences between stops as often as the daily write budget allows | A power cut |

Both tiers hold the same record:

| Field | Why |
| --- | --- |
| The name of the instance: the deployment, the program key (SHA-256 of the CXF source) and a digest of what is bound, which is the period and the offset, the parameter values, and for each input its name, point, what the point is bound to (every binding basis field of the point and of its device), unit, age limit (from AIO-1145 on the one in force at the last accepted frame), range and the settings for a device fault and for out of service. Until deployments exist (v0.5.1) the rule id and the equipment stand in for one. A row is found by these alone, and the rest of the name is then compared. The engine content id is beside them as an attribute | The snapshot belongs to exactly this instance. Any difference is another one. The binding revision (bn\_ id) is not part of the name: the loader reads the snapshot before the start stores the binding, and a new reason or approver in it changes nothing about the state. A point that was given another object or device keeps its id, but what the state was made from is another thing ([configuration-identity.md](configuration-identity.md), “Sections of the site configuration”). A new address or a new name of the point is no difference. For a gate its points count as well (AIO-77), and for a sequence those of its outputs (AIO-465) (design lead, 2026-12-25, AIO-685) |
| Engine version (three numbers) and node build | The engine version tells before decoding which snapshots this build refuses. The node build is for the log and refuses nothing |
| Frame number and engine time of the last accepted frame; the boot id, and the boot-clock reading and the UTC reading that the frame took before it copied its inputs, and whether the clock was trusted then; whether an orderly stop made the capture | The engine time is the `L` that a restore continues from. The rest measures the gap |
| For a fault rule, the silence that its inputs had left: for each input with a check of its own (an age limit longer than a period), its age limit less the age of the reading that the last accepted frame used, and of these the least. From AIO-1145 on it is the time from that frame to the moment until which the reading counted, as the frame copied it from the point table, and for an input with a `max_age` the shorter of this and what is left of the `max_age`. A rule without such an input has none | A rule that runs starts fresh when two readings of such an input are further apart than its age limit. This number carries that check over the restart, so the row needs no time of any reading (design lead, 2026-12-24, AIO-685) |
| The number of the node start that wrote it, and for a sequence a counter within that start | It stands in place of the run number, since a restored state goes on in a new run. Only the newest is ever restored. **A fault rule’s snapshot is good for the next start only:** a start takes it when the start right before it wrote it. After a crash soon after a restore it is two starts old, and the orderly stop that made it is no longer the last stop. So no mark has to be stored before the restored engine runs. An older copy of the store that is put back, by hand or by the return of an update, brings its start counter and its rows, so it passes this check once more. Then only the gap refuses them |
| The engine’s bytes | Never edited or migrated: they restore to exactly the bytes the engine gave. Their size is capped at 64 MiB, the engine’s own limit, and a larger one is refused with a typed error before it is read. A fault rule’s are stored as they are, and have to fit into one change of a service, 4 MiB with everything in it: a larger capture is not stored, and the log says so. Compression with zstd at level 3 comes with the sequences (AIO-465, v0.10), with the library that the log store chooses (AIO-1333); from then on the cap is checked while decompressing |
| SHA-256 over all of the above, written as the journal’s hash is | Detects a mixed-up or damaged row |

The hash has no key. It protects against damage and mix-ups, not against someone with full control of the machine; nothing on the box can. A bundle carries no snapshot, so none comes from another box (design lead, 2026-12-23, AIO-684).

For fault rules the table has one row for each instance. At a stop the state writer stores the captures in changes of a service, as many rows in each as fit inside its bounds (AIO-540). A row replaces the one of its instance. After them the rows that an earlier start left are deleted in pieces, also when this stop had nothing to capture. What is not stored inside the step is lost. A part of the set is safe, because each row is whole and names the start that wrote it, and an older row is never restored.

**An instance leaves a snapshot only when its run would go on at its next frame.** One that is held, that has no accepted frame in this start, whose last frame was a late one, or that has a report of lost time still to hear leaves none. From AIO-1145 on the same holds for one with an input whose stale-after has changed since its last accepted frame.

**A clock that was set back after the last frame.** At the capture both clocks are read once more. When they show a step back of more than 2 s since the frame’s reading, the record says that the clock was not trusted. Otherwise the gap over a reboot would read short by as much. Inside the same boot the boot clock still measures it. A step forward needs no such look, because it only makes the gap longer (design lead, 2026-12-24, AIO-684).

**A pause right before the stop.** The node looks at its clocks once a second, so a pause of the machine just before the last frame could be in the mark already with nobody told of it, and the next start would find no difference. So after its last frame and before its first capture, each scan thread has the node look at its clocks once more. When time may have been lost since the look before, no fault rule of that thread is captured. The look waits for nothing. The threads share the one watch of the clocks, so a look that panics or hangs costs the captures of its thread and of each one that has not looked yet. Their rules start fresh. The limit of the scan step ends the wait, and the stop goes on. After a look that panicked nobody looks at the clocks any more in that process, the supervisor included; the next start finds a step from the journal, as after a kill, when the machine did not restart in between (design lead, 2026-12-24, AIO-685).

The scan thread takes the snapshot between two frames and passes the bytes to the state writer, which seals and stores them, and compresses a sequence’s. It does not wait for the disk.

### How often

| Instance | To memory | To flash |
| --- | --- | --- |
| Active sequence | Every 60 s, when a hold has lasted as long as the command lease, and once at promotion or rollback for the instance that becomes active | At an orderly stop, and between stops on the cadence below |
| Shadow sequence | When a hold has lasted as long as the command lease | At an orderly stop |
| Fault rule | Never | At an orderly stop, after its last frame |

A fault rule continues only when no reading was missed (see “Continue or start fresh”). A snapshot taken on a timer would be older than the last frame and could never be restored, so none is taken.

A held sequence accepts no frame, so its state when the lease ends is its state when the hold began. The capture at promotion and rollback goes to memory only: nothing is restored at that moment, but without it a crash in the first minute after a promotion would find only shadow captures and start the active sequence fresh.

The flash cadence of the active sequences is worked out from a share of the daily write budget, and is never shorter than 60 s. The share is 0.3 GB of the 1 GB, a setting, which leaves the rest of the budget to history, the node store, logs and a reserve (performance budget, finding 3). At the design load, ten air handlers at about 91 KB and 190 terminal units, one round is 1.65 MB with terminal units at the mean of 3.9 KB and about 8.3 MB at the largest of 39 KB, so the cadence is between about 8 and about 40 minutes: the 91 KB were measured on one part of an air handler controller. The node works the cadence out from its own load and shows it. Many snapshots go into one write, because flash wears by the block and not by the byte. Captures are spread over the instances, so that their memory peaks do not coincide. All of this is configuration.

Sizes, as the engine measured them at its commit `377524cf`, which is newer than the one this node pins:

| | Median | Mean | Largest |
| --- | --- | --- | --- |
| Fault rules, as captured | 10.0 KB | 26.6 KB | 544 KB |
| Fault rules, compressed | 1.1 KB | 4.0 KB | 106 KB |
| Guideline 36 programs, as captured | 19.7 KB | 51.6 KB | 483 KB |
| Guideline 36 programs, compressed | 1.7 KB | 3.9 KB | 39 KB |

Five fault rules stay large when compressed, at 53 to 106 KB: HW-0011, VFD-0004, AHU-0022, VAV-0005 and SYS-0006. They are written once, at an orderly stop, like the others, and uncompressed. The relief fan part of an air handler controller is about 91 KB compressed. While a capture is made it needs up to 2.7 MB of memory for a fault rule and about 6 MB for that part. The sizes at the pinned library, on 64-bit ARM, and the time a capture takes, the air handler parts included, are AIO-398.

### Start-up

The order follows the restore procedure in the engine’s host documentation.

1. Nothing is written to equipment. Command authority holds sequence claims in its start-up grace period and has not yet renewed anything.
2. For each deployment the loader reads the newest snapshot of the two tiers and checks, in this order, its hash, for a fault rule the start that wrote it, its engine version, the name of the instance and the gap, before it decodes anything. A rule whose class always starts fresh is not looked up.
3. It builds a fresh engine from the exact program revision and restores the state before any frame runs.
4. The instance enters Warming and waits for real inputs. Stored input values are not trusted; the drivers must deliver fresh samples.
5. The first frame’s time is `L + T`: the snapshot’s last frame time plus one period, whatever time has passed; whether the gap is inside the limit is checked again at this frame. When it runs more than a quarter of a period late, it has its measured time, `L + T` plus how late it was, as every late frame has (owner, 2026-12-20), and what follows is what follows any late frame: a fault rule starts fresh at the next frame on time, and a daily rule and a sequence go on. The start still says `restored`, and the next run says why it began. The instance gets a new origin to match and a new frame tracker, and the first frame is not continuous.
6. The first accepted frame renews the deployment’s leases, and writes resume.

A seed belongs to a program key together with a digest of the bound parameter values, because a restore compares the parameters exactly. A tuning change makes a new seed, and the old snapshot is not offered to it.

If the engine refuses a snapshot for any reason, the host does not patch or retry it. The instance starts fresh and the refusal is recorded with its cause. A panic while the state is restored is such a refusal. It does not count toward the panics that park an instance, because the stored state is the cause. A state that hangs the loader is treated as a program that hangs it: nobody can tell the two apart from outside, so the program is marked and the state is not tried again (“Threads”). A fault rule’s is not read again. A sequence’s can be, at the next start, until a newer one has taken its place, and is refused again then (design lead, 2026-12-24, AIO-685). One that hung the loader must not be offered again at the next start, or it would park the sequence each time (AIO-465). What holds for a panic during the restore holds for a fault rule until its first frame is accepted: when the engine took the state and then refuses that frame, when the host refuses its answer, or when the instance panics while it has the restored engine. The start is fresh with `refused_by_engine`, the log says which it was, and the panic does not count toward parking. It can happen once in a start, and a program that is itself at fault panics again in its fresh engine, which counts.

Two panics near a restore count like any other, because the stored state cannot be their cause (design lead, 2026-12-25, AIO-685). One is a panic of the instance while the loader still has the state, in its input gate for example: the state is given up with `refused_by_engine`, and an engine that is handed over for it later is dropped. The other comes after the gap has ruled the state out in the same frame: the restored engine is gone at that moment, and the code stays that of the gap.

**What a start decided has one code** (design lead, 2026-12-23, AIO-685): `restored`, or fresh because of `no_snapshot`, `not_the_last_stop`, `other_engine_version`, `other_instance`, `damaged`, `refused_by_engine`, `gap_too_long`, `gap_unknown` or `class_starts_fresh`. The length of the gap goes with the first and with `gap_too_long`. The decision is final with the first accepted frame, and a gap that is too long or unknown only then changes it. The other way round there is one case: after a reboot, a clock that is not trusted yet leaves the question open. The state of a fault rule is kept until the first frame in which every input is current. If the clock is trusted by then, that frame measures the gap; if not, the start is fresh with `gap_unknown`, and the rule does not wait for the clock. Every other unknown gap drops the state at once. The first run of a start carries the code, whatever else it says of why it began, and a restored one has a word of its own for that. When more than one holds, the first counts in this order: the class, no row, the hash, the start, the engine version, the name, the gap, the engine’s refusal. Frames after the start in which an input is still missing do not drop the restored state: it waits for the first frame in which every input is current, and is dropped when the gap has become too long by then. The two limits of the gap are half a period apart, so only one instant can take the state: the wait helps only over one that was left out as too soon. For a fault rule the event of that first frame has the code, so a restore or a fresh start has no journal entry of its own: a second one for each of 2,000 rules would only double the journal at every start (AIO-687). A sequence has no such event, and its starts are journaled by AIO-465. Within one start only the first engine of a fault rule may be a restored one.

### Continue or start fresh

State that is too old is worse than no state: a controller would resume with an integrator wound for conditions from an hour ago. So each kind of instance has a limit, and the same rules apply to a restart, to a hold, to a suspend and to a rebuild after a panic. A hold is an outage of one instance: of a fault rule at once, of a sequence when it has lasted as long as the command lease.

| Kind | Continues from its saved state when | Otherwise |
| --- | --- | --- |
| Sequence | The gap is at most its continuation limit, set per deployment, 5 minutes by default. A fresh engine is restored from the last capture: after a restart or a panic the newest snapshot, after a hold the one made when the lease ended, after a suspend the state of the last accepted frame. The first frame is at `L + T`, its timers stood still over the gap. After a restart of the node it warms before it renews a claim; after a panic, a hold or a suspend it does not warm anew, since its inputs were good before | Starts fresh, with an event |
| Fault rule | The gap is at most one period and a quarter, and at most the silence that its inputs had left where the snapshot has that number, and an orderly stop made the snapshot: no reading was missed. (For the two daily rules AIO-464 says what holds.) Its first frame answers “not evaluated: restarted” | Starts fresh |
| The eight counter rules | Never, after any restart | Starts fresh |

Every fault rule has a restart class, in a checked-in table keyed by rule id and program key. Admission refuses a rule without one, so a new library rule is classed from its card before it runs (AIO-196). The gate fails when a rule of the pinned library has no row, or a row names no rule of it, so a changed program stops the pull request that advances the library and not a site (design lead, 2026-12-23, AIO-685). What a card says about a restart is about a fresh start: that a delay runs in full again, or, for AHU-0027, that the time of an override does not survive one. A restored rule missed no reading, so its time was watched without a gap. Such words alone never take a rule out of the first class, only a program that counts events, reads a date or judges a whole day (design lead, 2026-12-24):

| Class | Rules | After a missed reading | After a restart |
| --- | --- | --- | --- |
| Delay and window | 127 | Starts fresh | Restored inside the limit above, otherwise fresh |
| Daily | AHU-0023 and AHU-0024 | Runs every slot, with its input `sample_ok` false for a slot without a good reading. Never starts fresh for it | Restored inside the limit above, otherwise fresh. A restore keeps that day’s close under the four conditions below; a fresh start hides it |
| Counter | The eight counter rules | Starts fresh | Always starts fresh |

The daily rules judge a whole local day from 300 s slots. The engine lead ran a day whose setpoint moved normally until 18:00. A fresh instance after one missed reading at 20:00, or after a restart, gave a false fault at midnight, with `yDayOk` true. The rule accepts a day with only ten good samples, so masked slots alone do not protect it either: readings lost from 06:00 to 18:00 gave a false fault, and so did a first start at 20:00. The host therefore hides the close of a day, which then answers not evaluated, when one of these is true:

- **The instance did not run from local midnight,** for any reason: a first start, a fresh start after a restart, a pause, or a restore that does not meet the four conditions below. The reason is restarted.
- **More than one hour of readings was lost that day.** One hour is the default, set per deployment. Lost readings are failed reads, missed frames and lost time. A slot whose `sample_ok` is false is not one by itself: a stopped fan makes it false too, and that is normal. The reason is input held, with “readings lost” and their length as its cause.

A restore keeps the day’s close only when all four of these hold, which the engine lead confirmed on 2026-12-19 by replacing the engine after every one of 280,332 frames with no output changed:

1. The snapshot is from the last frame that ran, and the first frame after the restore is at `L + T`: no slot was missed. A fault rule’s snapshot is made only at an orderly stop, so this is a restart after an orderly stop whose gap is inside the limits under “Gaps”.
2. The host’s own day records are saved with the snapshot and restored with it: whether the rule has run since local midnight, and the length of readings lost that day. A day that was already hidden stays hidden.
3. `local_day`, `sample_ok` and the setpoint are read again before the first frame, as after any restart, and the clock is trusted.
4. The engine version and the bound parameters are those of the snapshot, as for every restore.

Otherwise the day’s close is hidden, as above. So a restart after an orderly stop costs nothing when the state is restored. Any other restart costs both rules one day’s close, and so does a quick reboot whose next instant falls badly (“Gaps”): a missed check of a severity 3 rule, never a false fault.

A rule that samples runs only at the period it was built for, 60 s for VAV-0007 and 300 s for AHU-0023, and admission refuses another.

More cases follow from the same rules:

- **A fault rule that runs,** unless it is a daily rule, starts fresh at any frame that is not continuous, except the first frame after its own restore. After a late frame it also starts fresh at the next frame on time, although that frame reads continuous: whatever ran in the late frame is dropped, and the run that counts begins there. The fresh instance comes from the program’s seed.
- **A fresh instance starts at the first frame in which every input is current.** On a stale value it would read not continuous at once, and start again.
- **A fault rule never sees a substitute.** Every frame on one is not continuous, so the rule would start fresh in each of them and never answer. Its bindings therefore offer hold only; see “The input gate”.
- **A daily rule is never held for an input.** In a slot without a fresh, valid reading the host runs it with `sample_ok` false and a finite placeholder, which the rule leaves out of the day’s range: the last good value, or 0.0 when there is none, never NaN. This is the one value the host supplies without a binding that names it. It is a requirement of the rule’s card and not a substitution: the rule never judges on it, and it needs no approval of its own. The host sets `sample_ok` as the card says: true only for one fresh, valid reading with the supply fan proven on. Fresh means read since the slot before, so a repeated sample makes it false. The binding names the point that proves the fan, or the speed point, marked as the fallback that the card allows: a measured speed above 20 % counts only where no proof is configured, and a proof that is stale or failed never falls back to speed. The person who makes the rule live approves that binding. An invalid clock or local day still stops the rule, as the card says.
- **A sequence that is held again and again is parked** (decided by the owner, 2026-12-19). Each sequence has a budget of paused time, 10 minutes in any rolling hour, a setting. When a release would pass it, the instance is parked and not restored. Its claims stay released, the field devices keep their own control, an alarm says that the sequence was held repeatedly and names the input, and only a person resumes it. What counts: the time from the end of the lease to the release, for holds that end in a restore. A hold longer than the continuation limit starts the sequence fresh, as before, and does not count towards the budget. A restart, a suspend and a panic are not holds. The count survives a restart of the node. A shadow sequence has the same budget, so that its report shows what the active one would have done.
- **A sequence that starts fresh again and again after holds is parked too.** A sensor that fails for 6 minutes every half hour passes the continuation limit each time, so the sequence starts fresh each time and nothing counts as paused time. The third fresh start after a hold within any rolling hour parks the instance, with the same alarm and the same rule that only a person resumes it. This count survives a restart of the node, and a shadow sequence counts the same way. An agent run, one that an agent started and nobody has taken over or promoted, is parked too, but posts no alarm ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). One long sensor failure is still one fresh start and needs no person.
- **A fault rule that was held,** unless it is a daily rule, starts fresh when the gate lets it go. A restored rule that has had no frame yet is not one of them: it waits (“Start-up”). It answers “not evaluated: input held” during the hold. A timer that had run before the hold would otherwise count the whole hold: with AHU-0039 a fault could be raised at the first frame after it, from two readings.
- **After a fresh start a fault rule does not judge yet** (built with fault rule admission at v0.5.1 Faults, AIO-824). It answers “not evaluated: restarted” for its warm-up span: the latest time at which the fault output can show a condition present from the start, from the bound parameters. Admission carries an arrival time along each path, 0 at the inputs, takes the latest where paths meet, and moves it through each block by the engine’s table: a block with no state passes it on; `TrueDelay` adds its `delayTime` (with `delayOnInit` false, at once if the arrival is 0); the timers add their time to the “passed” output; `MovingAverage` adds its window; `TrueFalseHold` and the fall of `TrueHoldWithReset` add at most the hold; `Proof` adds at most its feedback delay and debounce; `Pre` adds one frame; a `Sampler` moves it to the first multiple of its sample period at or after it, and a `UnitDelay` one period past that; `ZeroOrderHold` and `FirstOrderHold` pass an arrival of 0 at once and otherwise act as `UnitDelay`. After each block the arrival is rounded up to a whole frame, because a block changes its output only in a frame: two delays of 7 s at a period of 5 s need 20 s, not 14 s. The table holds only for a run whose first frame is at engine time 0, because samplers count their instants from there. So a sampler adds nothing only when nothing before it delays the condition. The longest single delay is not enough, because in 34 rules they follow one another: AHU-0018 needs 45 minutes, not 30. Admission works the span out. A test compares it with the rule’s own vectors; admission refuses nothing for a difference between them, because many scenarios start healthy and a first fault later than the span is normal. No figure follows from parameters alone for a hysteresis (a comparison with `h` above zero among them), a counter, a latch or a triggered block, a PID controller or other integrator, a pulse, an edge other than the one below, or any path through a feedback loop: started inside its band, a hysteresis keeps its start value for as long as the input stays there, so no span is right. Admission refuses a rule with such a block on the path to its fault output, except the rules on a named list, each tied to the handling this note already gives it. At `37b6f1f4` the list holds 13: AHU-0023 and AHU-0024, which have a loop and are covered by the hidden day; VAV-0007, VAV-0008 and VAV-0009, which have a loop and are covered by their ready outputs; and the eight counter rules, which have an `OnCounter`, always start fresh and do not judge for the warm-up their cards state. An edge (`Edge`, `FallingEdge` and both `Change` classes) passes an arrival on unchanged when only blocks with no state stand between it and a `MovingAverage`: it answers in the frame in which its input changes, and the average behind it sets the time. After the `MovingAverage` the table above applies as usual, so a `TrueDelay` adds its `delayTime`. A delay, timer, latch, counter or hold between the edge and the `MovingAverage` leaves the path with no figure. When the arrival at the edge is 0, add one frame, because a fresh edge block compares its first input with its start value and not with the input before the restart. The engine lead confirmed this on 2026-12-20 (engine #1276). It gives HW-0011 3900 s, VAV-0005 4500 s and VFD-0004 2100 s, each with `h = 0` on its `Greater` blocks, the default; a bound `h` above zero makes the comparison a hysteresis and leaves the rule with no figure. In all three the arrival at the `Change` is above 0, because a `MovingAverage` comes first. The other 124 have a figure, equal to the sum this note used before. A test of the case of an arrival of 0 at the edge waits for a measurement the engine still owes on #1276; no library rule has that case today. A new library rule that has no figure and is not on the list is refused until it is classed. A rule’s own ready outputs (`yWindowValid`, `yLoadOk` and the like) do not replace the span. They say that the inputs are usable, not that the delays have run: in 41 of the 137 rules all of them can be true earlier, and FCU-0001 is ready after 1 hour but needs 2. So the answer is clear only when the span has run and every ready output is true. VAV-0007, VAV-0008 and VAV-0009 add up evidence and can need longer than their span; their ready outputs cover that. For a daily rule the hidden day above comes first, and `yDayOk` counts only for a day that it lets through. AHU-0039 has two delays of 15 s side by side and needs 15 s, which is three frames at its period of 5 s.
- **No valid snapshot.** The instance starts fresh. After a power cut only the flash tier is left, so for a sequence this is the usual case when the flash cadence is near the limit or above it.
- **The gap is unknown,** because the clock was not trusted at both ends of a reboot. Every instance starts fresh. After a reboot the loader waits for the first trusted clock before it decides this for a sequence, for as long as command authority does (a site setting, 2 minutes by default). Otherwise every sequence would start fresh while its claims are still being decided. When the wait ends without a trusted clock, the gap is unknown and the sequence starts fresh. One clock trust gate (AIO-83) decides whether the clock is trusted. Command authority releases leased claims in the same case, except Schedule claims, which hold 60 minutes (AIO-56).
- **The engine version changed in a node update.** Every instance starts fresh. Every snapshot is refused by version, before it is decoded, with one summary in the journal, `runtime.snapshots.refused`, which says how many there were and which version wrote them. The node writes it, with itself as actor and subject; this is the requalification pass of the deployment note. Instances restart in order: active sequences, then fault rules, then shadows. Decided 2026-12-19 (AIO-64): a requalified active sequence whose vectors and last-day replay give the same outputs returns to active once warmed, with the named person’s update confirmation as the act; any changed output sends it to shadow.

**Minimum on and off times.** A sequence’s own anti-short-cycle timer also stands still over a gap, so after a gap it can be wrong about how long a machine has been off. Decided by the owner on 2026-12-19: timers stand still inside the 5-minute limit, and a sequence that starts compressors or burners may command equipment only after a person confirms that the field device enforces its own minimum on and off times (AIO-257; the deployment note has the rule and how the node knows such a sequence).

A fresh start of an active sequence is recorded and raised as an event, because the equipment may see a step. A deployment may set a settling time during which its outputs are withheld after a fresh start; the default is none. This is the one warm-up field: the sequence deployment note’s warm-up refers to it, and command authority’s start-up grace lasts until the instance leaves Warming, bounded by the warming limit.

### Planned shutdown

Scheduling stops. Each instance is captured after its last frame, one at a time, on its own scan thread. The writer packs the captures into as few changes as their bounds allow and flushes them to the flash tier. Only then does command authority release automation claims, at its own pace, as its note describes. The stop does not ask which engine runs next: a start with another version refuses the captures, and the writing is all that is lost.

The step of the state writer comes right after that of the scan thread and before that of the fault recorder. It has 8 s for all its changes, and each has one try: five for a store that is busy, two for a change itself and one to spare. The first change that fails ends the step, and only the snapshots that are not stored by then are lost. AIO-398 measures on the board how long many captures take, on the scan thread and in the store. AIO-465 sets the limit anew when many sequences are captured (design lead, 2026-12-23, AIO-684).

The recorder then writes one entry for each fault rule, `faults.rule.stopped`, after the last event that waited: when the rule last answered fault or clear, or that it never did; the first frame after that without an answer; and how many frames the engine refused and how many were lost since its last event. The change that has a rule’s entry also puts that time into the recorder’s own row for the rule, where the next start reads it, so it is exact after a planned restart. These are changes of the recorder’s own, apart from those of the snapshots, and one holds at most 2,048 rules: only the recorder knows these figures, and neither record needs the other. The step of the recorder does not grow for it: there is no entry when no try fits any more, when an event still waits, when the rule had no stored event in this session, when the recorder does not know its session, or when it was replaced or parked while the node ran. A reader then falls back to the last stored answer, as after a crash, and does not know how many frames were refused (AIO-687). A session without an event has no entry because the row gets its number only with one, so the next session would take the same number again; the row still has the time of the stop before. Each change with such entries waits 1 s at most for a busy store and is tried once, and the first that fails ends it. So each adds at most 3 s before the releases, unless the disk holds up its commit, which only the step’s limit ends (design lead, 2026-12-24).

## Resource limits on ARM

The edge reference box is chosen (owner, 2026-12-22, AIO-21; [performance-budget.md](performance-budget.md), “The three hardware classes”). This section was written before that choice, for a 64-bit ARM board with four cores, 2 to 8 GB of memory and eMMC or SSD storage, running Linux. Its rules hold on the chosen board and on a server. None of the figures below was measured on ARM hardware.

### What is known

| Fact | Source | Limit of the evidence |
| --- | --- | --- |
| A 213-block Guideline 36 controller takes about 2.5 µs per frame; small graphs 0.07 to 0.2 µs | Engine benchmarks, Apple M5, release build | One desktop processor. The engine says these are observations, not promises, and reports no tail latency |
| An accepted frame through the position-indexed entry allocates nothing | Engine tests, run on every pull request | Two documented exceptions: a sort block wider than 64 inputs, and a frame that emits more warnings than any before it |
| The engine is built and tested natively on 64-bit ARM Linux on every pull request, and results match x86-64 bit for bit on the tested set | Engine CI | Linux only. macOS is a development convenience, not a deployment target |
| Loading a 400 KiB controller takes about 2.6 ms | Engine benchmarks, same machine | Measured before a later ingest change that added roughly 10 percent |
| Memory per instance, snapshot size, snapshot cost | Engine benchmarks, and the engine lead’s table of 2026-12-19 (see “How often” and the amendments at the end) | Not measured on a board. The sizes do not depend on the machine; the times do |

### Rules

**Supported targets.** 64-bit ARM Linux and x86-64 Linux. 32-bit ARM is not a target for the first release: the engine has no test evidence there.

**Processor budget.** The scan threads together may use half of one core at the site’s design load, and one core on the server class ([performance-budget.md](performance-budget.md)). The budget is a box setting of the group Supervision and resources, with the figure of the class as its default. The host measures every instance’s frame time, keeps a running mean and a maximum, and adds up cost divided by period for each scan thread. A new deployment that would take the threads together past 80 % of the budget is refused at admission with the numbers shown. Shedding begins at the whole budget, so a set that was admitted has room for a cost that was measured too low.

**Memory budget.** A ceiling on the memory the runtime may hold, set from the board’s size. Until the engine can report an instance’s footprint, the host measures it once per program revision and engine version on the loader thread and multiplies; an engine pin advance re-measures every program before admission, because the engine can change what a load reserves without changing any content id. A load takes more than what stays: a controller whose text has 419 KB keeps 687 KB and needs 2.25 MB at its peak. So admission also leaves room for the peak of one load, since the loader makes one engine at a time. The length of a program's text is no measure for admission: a long moving window takes memory however short the text is, and a changed parameter gives an instance a graph of its own. The resource meter uses the text for its estimate until the host measures, and says that it is one (AIO-394; engine #1252, planned for 0.20.0, reports the bytes). A deployment that would pass the ceiling is refused at admission. Running out of memory is never discovered by a running frame.

**No allocation on the scan path.** Input copies, output batches and the due list use buffers sized at admission. There are two stated exceptions: capture mode, and the fresh engine of a fault rule after a gap (“Threads”).

**Storage wear.** The node has a daily write budget, which snapshots share with history and the journal: 1 GB of logical writes a day for the smallest class of box (AIO-393). Snapshots of 200 sequences every 60 seconds would break it: at least 1.1 GB a day compressed, and 14.9 GB uncompressed. So that timer writes to memory. Active sequences have a share of the budget, 0.3 GB at the smallest class, and it sets how often they go to flash. Everything else goes to flash once, at an orderly stop. A deployment that would break the budget is refused at admission, like one that breaks the processor or memory budget.

**Scheduling class.** The scan threads run at normal priority by default. With one-second periods and leases three periods long, the node does not need a real-time kernel. A raised priority is a configuration option for a busy board, not a requirement.

**Shedding.** When the scan threads are overloaded for a sustained time, the host raises an event and sheds in a fixed order: shadow sequences first, then fault rules, and never an active sequence. One comes before that order: a rule that overloads a thread by itself (owner, 2026-12-23, below). A shed instance is Parked with that reason and returns only when a person or the load allows. It is built in v0.5.1, when a node first runs more than one rule (AIO-197); until then an overrun is only recorded. How it goes (design lead, 2026-12-23; the figures are chosen, and AIO-400 looks at them again):

- **What counts is the thread’s own processor time.** A thread is overloaded in one of two cases:
  - All scan threads together used more than the budget, as a mean over the last five minutes, and this is the one that used most.
  - In at least three of the last five minutes it lost frames by its own work. It did when its own clock ran for at least half of the time from the instant at which the first lost frame was due to the end of the work that made it late. So a thread that is busy all the time counts, also where the budget is a whole core and it can never pass it.
  - A thread whose clock stood still meanwhile was held up by something else on the box. Shedding would blind the building and win nothing, so that is recorded and nothing is shed.
- **Five minutes,** because the longest usual period of a fault rule is 300 s. So a moment in which all the slow rules fall due together is never taken for overload, and nothing is shed in the first five minutes after a start.
- **The reads of live logic stop first** ([graph-views.md](graph-views.md)), before any instance is shed.
- **The one that causes it goes first** (owner, 2026-12-23, amending the order of 2026-12-19). An instance overloads a thread by itself when its mean cost alone is over 80 % of the budget, or when its frame alone makes others lose theirs in the case above. To pause the others would not help, so it is shed before every other, whatever its severity and whether or not it has an open case. An active sequence is never shed, for this reason neither: when it is the one, nothing is shed for it and an alarm names it.
- **Otherwise a step sheds from the head of the list** that the fault service gives, cut to the instances of this thread, until the measured cost is down to 80 %: of the budget in the first case, of what the thread used in the second. At most 300 in one step, so that its journal entry can name them. The next step comes only when the thread has run for five full minutes since the last.
- **An empty list** with the thread still overloaded is an alarm.
- **The cost of an instance** is its processor time by the clock of its thread, as a mean, divided by its period. That of a shed one is its last mean before the step.
- **The return** goes in the reverse order, not before 10 minutes after the thread’s last step, and only as far as the cost of those that return keeps all threads together under 80 % of the budget, and this thread under the figure that its last step went down to. It passes over one that does not fit and goes on with the next. A rule that was paused because it overloads a thread by itself never returns by itself, whatever its cost, since one long frame can have a small mean: a person brings it back, or another revision, or a start. A return is a journal entry as well. When the thread has to shed again within an hour after a return, the 10 minutes double, up to an hour. A day without shedding puts them back to 10.
- **An instance that returns starts fresh,** with an engine made on the scan thread as after a gap. `shed` is the one reason for Parked that ends by itself, but for a rule that overloads a thread by itself. It is not stored: a start runs every instance again. A person can bring one back earlier (AIO-1048), and it can be shed again like every other.

**Start-up.** Each program revision is loaded once and seeded, so start-up cost follows the number of distinct programs, a few hundred at most, not the number of instances.

## Failure handling

The rule behind every row: a failure stops renewals, and a stopped renewal lets go. The host never drives equipment toward a value of its own choosing. That is command authority’s per-point setting, and beneath it the field controller’s own logic.

| What fails | What the host does | What the equipment sees |
| --- | --- | --- |
| An input is stale, down, out of range or not finite, or its device reports a fault | Applies the binding’s reaction. With Hold, the frame is not run and the instance is Holding | Leases lapse after three periods; each point follows its behaviour on loss |
| The engine refuses the frame (type, domain, time) | No state changed. Holding; retried at the next period with new inputs | Same |
| A numeric fault inside the frame | Checked mode discards the frame and keeps the previous state. Holding; the fault names the block | Same |
| The same refusal persists | A sequence: after a set number of consecutive refusals or a set time it is Parked and an alarm is raised (AIO-465). A fault rule goes on trying and its answer says so; from v0.5.1 a person learns of it, and whether it is parked then is settled there (AIO-1099) | Same, until a person acts |
| A panic inside a frame | Caught at the instance boundary. The engine marks itself unusable, so the host drops it, records the inputs of that frame, and rebuilds it once: a sequence from its last snapshot inside the continuation limit, a fault rule fresh. The frame that panicked answers that the rule is not running because it is loading, and the new run is marked as begun by a panic. When its program has hung the loader, no engine is ordered and that frame parks the instance (`engine_build_stalled`, AIO-756). A second panic within an hour parks it as `panicked`, whether the program hung the loader or not. The hour is on the boot clock and counts from the first of the two; the count is in memory only | Same |
| An instance loses an instant while its thread is at work, by a slow frame of its own or of a neighbour | Counted as an overrun of that scan thread, once for each lost instant; the lost frames are skipped, not queued. One log line for a run of overruns, at its end or after a minute (AIO-661). From AIO-621 on the journal has an entry there too, `runtime.scan.overran`, and a run that went on past the minute has a second line and entry at its end. A thread has at most one entry a minute. What comes sooner is held back, and when the minute is over one entry tells of all of it. After a refused entry another is tried a minute later with what that one had. When nobody knew whether it was stored, it counts as refused, so the frames can be in two entries, and are never missing because of it. The node writes them, as actor and subject. What has no entry at the stop has a line in the log. A thread that wakes late, as after a suspend, has not overrun: those frames count as skipped. A thread that stays overloaded sheds from v0.5.1 on (“Shedding”, AIO-197) | Nothing, unless three frames in a row are lost |
| A scan thread stops making progress | The supervisor stops reporting to the service manager and ends the process, which restarts with its claims kept (supervision note) | Leases lapse during the restart; the start-up sweep and grace period apply |
| The output queue is full | The batch is dropped and counted. The frame is not run again | A missed renewal |
| Command authority refuses a claim for bounds | Shown as a deployment fault. Repeated refusals park the instance | The refused value is never written |
| Storage for snapshots fails, in either tier | An alarm is raised, and snapshots go on in the tier that works. Frames continue from memory | Nothing now. A restart uses the newest snapshot that is left, inside the limit of its kind, and otherwise starts fresh |
| The wall clock steps, back or within the lost time limit | Nothing. Scheduling and engine time use the monotonic clock | Nothing |
| The machine is suspended and resumes | Every instance missed frames. A sequence whose lease still runs takes one longer step. For one whose lease has run out it is an outage: inside its limit it continues with its timers stood still, and after a longer gap it starts fresh. A fault rule that missed a frame starts fresh; a daily rule goes on and hides that day’s close | A lease that ran out meanwhile has lapsed |
| The hypervisor pauses the machine and resumes it | Not seen until the wall clock is corrected; then it is lost time. Values are stale until read again and the next frame is not continuous, so a fault rule starts fresh; a daily rule goes on and hides that day’s close. After a confirmed loss longer than its continuation limit a sequence starts fresh | A confirmed loss takes its length off what every lease has left. On a virtual machine without the clock profile, automation writes are refused from the start |
| Memory runs out | Admission refuses before this point. If it happens anyway the process aborts and is restarted | As for a restart |
| The node loses power | Nothing can be done until it is back. Command authority’s note covers this as the hard stop | Values stay in their priority slots until restart |

### What the host records

For each instance: its state and the reason for the last change, frames accepted, held and skipped, substitutions by input, frame time mean and maximum, the number of frames the engine refused and the last refusal, the age of the last snapshot. The first refusal of a series is an event with the engine’s typed error, because it is a sign of a defect, and so is the first one with another error. Every refusal is counted. A rule that is refused in every frame would otherwise write an event every few seconds without end (build lead, 2026-12-19, to be confirmed by the design lead). These are points and API fields, so the workspace, an alarm rule and an agent all read the same facts.

**The boundary of a panic** is everything that works for this one instance: its input gate and trackers, making its engine, the frame, reading the outputs, dropping the engine. What the panic may have left halfway is made new, and which inputs have been good once is kept. A panic in what the instances share, such as the list of what is due or the queue to the services, ends the scan thread, which is a core fault. Were the gate outside, one odd input value of one rule would end the node again and again (design lead, 2026-12-23, AIO-663). The frame that panicked gives a record like every other, with its inputs as far as they were read; the panic's own text goes to the log only.

When a frame panics or is refused for a numeric fault, the host keeps the inputs of that frame. Together with the last snapshot, or for a fault rule the inputs in history since it started, they reproduce the fault on a desk, and they are what an engine bug report needs.

### What the host does not promise

A held sequence is not a safe building. If the field controller’s own logic is not safe when released, no host can make it so. That is why the deployment and command authority notes require a fallback on the device before automation may drive an output directly.

## AI off and AI on

The host is the same with AI off and with AI on. It runs deterministic programs on a clock, and no agent is in the frame path.

With AI on, an agent reads what the host records (instance state, hold reasons, substitutions, overruns) through the API, and can propose a deployment or a binding change. Under a grant it starts a shadow run of a rule or routine that it wrote ([agent-tools.md](agent-tools.md)). It cannot promote, cannot change a period or a continuation limit on a running deployment, and cannot reach a scan thread. With AI off, the same facts are on the workspace for a person.

## Options rejected

| Option | Why not |
| --- | --- |
| Wait for the engine’s planned reference host (`oce-host`, after engine 1.0) | Decided 2026-12-18: the host is built in the platform. Where the engine ships a tested helper the host uses it instead of its own copy |
| Run compiled blobs instead of CXF programs | The deployment note found blobs carry no metadata and are locked to one engine version; nothing here needs them |
| Run frames as fast as inputs change (event driven) | The engine’s timing rules want frames on a fixed grid, and evidence is produced at a fixed step |
| Replay missed frames after a gap | The engine advises against it; old inputs are gone, and the equipment has moved on |
| Edit parameters on a running instance | The engine treats it as a full restart of state; decided against on 2026-12-19 |
| Let the host write a safe value when it holds | Two places would then decide what safe means. Command authority’s per-point setting is the one place |
| A message bus between drivers, host and services | The platform outline chose direct calls and one point table; a bus adds a queue to every input |

## What this asks of the engine, library and drivers

The host is built on what the engine has today. Four items would make it smaller or better founded. Two are already open.

| Repository | What exists today (read in the code and docs on 2026-12-19) | What this note asks |
| --- | --- | --- |
| open-control-engine | Done on engine development (2026-12-19): crate `oce-cadence` (#1275) gives the planned instants, and `Engine::last_frame_time` (#1274) returns the time of the last accepted frame, the snapshot’s own after a restore. They are in the pin since the library release on engine 0.13.0 | Nothing |
| open-control-engine | Issue #1239: design merged (#1256). Left of it: the tracker (#1271, engine 0.13.0, being built as designed on 2026-12-20, with the clock check of the cadence note's §3.5 as a helper in the same crate; names are final when it merges), the flag in replay (#1272) and explicit binding of inputs the host provides (#1273). By the engine lead's estimate both come in engine 0.14.0, and #1273 in 0.15.0 if the library change it waits for is late. On #1273 the engine owner decided on 2026-12-23 for a small table in the binding request, which fits the continuity flag and refuses `sample_ok` and `local_day`. On #1272 the engine owner decided on 2026-12-20 that replay keeps one continuity schedule per input, as the live node does | Nothing new. The host depends on them, and checks each frame's stamping reading with the engine's helper once it is in the pin |
| open-control-engine | Benchmarks report frame and load time on one desktop processor. Memory per instance, snapshot size and snapshot cost are not reported | New: add those three to the observation harness and run it on the native 64-bit ARM runner; and a way for a host to read an engine’s memory footprint, or a documented bound, for admission |
| open-control-engine | Model time is host-supplied seconds. The documentation does not say which classes read absolute time or what origin they expect | Filed as #1244, planned for engine 0.15.0 with the hold-back time per block class (#1276). Until then the host keeps its own tables |
| open-control-engine | Issue #1241, done: which leverage crates a host may link | Nothing. The host would use `oce-replay` to reproduce a recorded fault |
| open-control-engine | Position-indexed frames, run seeds, checked mode, snapshots with version and target checks, replay records, a thread-safe handle | Nothing |
| open-control-library | Vectors and witnesses carry a clock step | Nothing now. AIO-16 should confirm that every bundle states the step a host must run it at |
| rusty-bacnet, rusty-modbus, rusty-haystack | Not touched by the host | Nothing. The host has no driver dependency at all |

### What the engine and library review changes here

The engine and library side reviewed four related issues on 2026-12-19. Three of its points shape the host.

- **Leverage crates are outside the 1.0 freeze** (owner decision). A host may pin them by commit at its own risk, and must pin one commit for the whole set. So the scan path uses `oce-api` only, which is the surface that freezes. `oce-replay`, `oce-bind` and the others are used off the scan path, behind one module of the host, at the same commit as the engine pin. That module owns every replay run. It takes frames through a port that it defines and `kelva-history` implements, on a worker thread, and it is the first work shed under load ([histories.md](histories.md), “History as replay frames”; AIO-916).
- **Bundle digests move while content ids do not.** Confirming a mapping in the library changes a bundle’s bytes, so its registry digest changes even though the program is the same. The host keys instances, snapshots and run records on the program key, the SHA-256 of the program’s CXF source (AIO-17), never on a bundle digest. The engine content id and engine version are attributes, shown and checked but never used to look anything up, because a bare content id can change meaning across an engine pin advance. A new bundle digest with the same source is the same program revision and needs no restart.
- **Hand binding is the common path for now.** At library `37b6f1f4`, 41 of 137 fault rules have an eligible plan, and outputs are bound by hand in the first version. The host therefore treats a manual binding exactly as a binder-made one, and its “unable to start” and hold reasons name the input, because a wrong hand binding will show up first as an instance that never leaves Warming.

What this asks of other platform notes:

- **AIO-8, driver binding:** the nine-point boundary above.
- **AIO-15, command authority:** nothing changes in the accepted note. The lease length (three periods, at least ten seconds) and the shape of the output batch stay proposals until implementation.
- **AIO-31, sequence deployment:** carry the period, the continuation limit, the settling time and the “always starts fresh” mark on the deployment record.
- **AIO-16, fault detection:** accept the continuity and out of service marks with each fault output.
- **AIO-21, hardware:** storage must tolerate the daily write budget of its class, 1 GB of logical writes a day on the smallest (AIO-393).

## Owner decisions needed

Brought one at a time as decision cards, in this order. The status column shows which are answered.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Do engine instances share a few scan threads, or does each get its own thread? | A few shared scan threads, each instance pinned to one | Decided 2026-12-19, as recommended |
| 2 | After a restart or a long hold, when does an instance continue from saved state and when does it start fresh? | Continue inside a limit set per deployment (default 5 minutes for sequences, 60 for fault rules); otherwise start fresh and raise an event | Decided 2026-12-19, as recommended. The design lead changed the default for fault rules the same evening to “no reading was missed”, which their cards ask for. The owner decided then that a sequence’s timers stand still inside its limit (AIO-196, AIO-257) |
| 3 | May an input of an active sequence be substituted (last good value or a fallback) when it goes bad, or must the sequence always hold? | Allowed only where the binding names the substitute and a person approved it with the binding; hold is the default | Decided 2026-12-19, as recommended |
| 4 | When the node is overloaded, what is shed first? | Shadow sequences, then fault rules, never an active sequence; every shed instance is reported | Decided 2026-12-19, as recommended. Amended 2026-12-23 (owner): a rule that overloads a thread by itself goes before them |
| 5 | May the two new engine items be filed as public issues in OCE? | Yes, technical text only, as with the earlier follow-ups | Decided 2026-12-19: file both. Filed as OCE-1223 and OCE-1224 |

## Follow-up issues this note creates

The two engine items were filed on 2026-12-19 after the owner’s approval. The two platform items wait for AIO-21 and AIO-20.

- [Engine #1243](https://github.com/jscott3201/open-control-engine/issues/1243), filed: observations for memory per instance, snapshot size and snapshot cost on 64-bit ARM, and a readable footprint.
- [Engine #1244](https://github.com/jscott3201/open-control-engine/issues/1244), filed: documentation of classes that depend on absolute model time.
- AIO: a measurement pass on the edge reference box (AIO-200) (frame time tail, memory, snapshot size, start-up time).
- AIO: implementation issues for `kelva-runtime`, cut in AIO-20.

## Follow-up after the engine’s review (2026-12-19)

The engine side reviewed both new issues (OCE-1223 is GitHub #1243, OCE-1224 is GitHub #1244) after this note was accepted. Its owner decisions change three things here. Where this section and the text above differ, this section holds.

**No footprint method yet.** #1243 keeps only the published byte figures: a loaded engine, one child engine, snapshot length and allocations per capture. A way for a host to read an engine’s footprint becomes a separate design-note-first issue in the engine’s 0.19.0 facade pass (engine #1252; it was planned for 0.14.0). The host is not designed against such a method. For the memory budget it uses what exists today: the load-retained and load-peak byte columns in the engine’s benchmarks and the test census of the bytes a child engine adds beside the shared graph, plus its own one-time measurement per program revision.

**No ARM timing from the engine for now.** Byte counts are the same on any 64-bit target and are published first. Frame timing on ARM waits for target hardware, because the hosted ARM runner is a shared virtual machine and would not represent a device. The measurement pass on the edge reference box (AIO-200) is therefore the only source of ARM timing, and the processor budget stays a rule without numbers until then.

**Time base by class kind.** The engine will add a per-class catalog field with three kinds, design note first. The class lists below were read from class names and are not yet verified per implementation.

| Kind | Classes (unverified) | What the host does |
| --- | --- | --- |
| Calendar origin | CalendarTime, CivilTime | Refuses them at admission, except in the eight counter rules |
| Parameter-anchored | Sources.Pulse, SampleTrigger, TimeTable, Sources.Ramp and Sources.Sin | Runs them once a named person has confirmed that the start does not matter. They count from the start of the instance, so none of them knows the time of day |
| Parameter-anchored | The sampled Discrete classes | Runs them, at the period the program was built for. About twenty fault rules use them |
| Differences only | The timers and dwell classes | A clock from zero is fine |

Until the field lands, admission reads the kind from the class names above. This section first gave programs of the first two kinds a calendar-anchored time base. That was withdrawn on the evening of 2026-12-19: every instance counts its own time from zero (see “The time a program sees”).

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C), the data flow review (DF) and the loose ends doc. No owner decision of this note was changed.

1. Program key: instances, snapshots, run records and output batches cite the SHA-256 of the CXF source (AIO-17); content id and engine version are attributes only (DF1; AIO-196, AIO-198).
2. A binding revision is a minted bn\_ id, immutable, holding the whole input map (DF2).
3. Quality uses “bad” with its cause, not “fault”; device flags stay apart from quality; replay uses this gate byte for byte (DF6, DF9; AIO-62).
4. One input gate, this note’s: the binding range narrows the point range and never widens it; rate and skew are optional binding policy (DF7).
5. Schedule countdown inputs arrive as a next-change instant and a beyond-horizon value; the host converts to seconds at frame time (DF8; AIO-91).
6. A frame record carries its nominal instant and its wall label (DF10). Replaced the same evening by engine time, frame number and the readings of both clocks; see the last section of amendments.
7. Deployment mode (configured) is separate from instance state (runtime); site model changes follow the AIO-9 decision (DF12).
8. Outputs are published points whose id survives revisions; no per-frame receipt (DF13; AIO-130, AIO-194).
9. A refused or failed write is a recorded outcome; repeated refusals park; holding a deployment is a person’s or the host’s act (C1; AIO-199).
10. Untrusted clock: one clock trust gate; an instance whose gap spans a reboot starts fresh (within one boot the boot clock measures the gap), Schedule claims hold 60 minutes (C2; AIO-83).
11. Settling time is the one warm-up field; command authority’s grace lasts until Warming ends (C8).
12. Requalification restart order (the time anchor it kept was withdrawn later, see the last section of amendments); a requalified active sequence with the same outputs writes again once warmed, on the update confirmation, and a changed one goes to shadow (decided 2026-12-19, loose ends question 4; AIO-64, built in AIO-223).
13. Fault rule deployments may also run at 150, 180 or 300 s (amendment agreed with AIO-16 and recorded on AIO-7; it had not been written into this note).
14. Snapshots live in the one node store SQLite file (loose ends; AIO-79). Since the afternoon of 2026-12-19 that is the flash tier; see “Amendments on lost time and snapshot tiers”.

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review, checked against engine `707105d9` and library `86cc2ac`. Owner decisions are marked.

- **Pinning.** The node takes its engine commit from the library’s `ENGINE_PIN` and pins `oce-api` and every leverage crate at that exact `rev`, never a tag or branch: Cargo treats a tag and its commit as two sources and builds `oce-api` twice (`docs/facade-contracts.md`, “Crates a host may link”; AIO-75).
- **Leverage crates.** All stay outside the 1.0 freeze except one: the new `no_std` frame cadence crate that computes frame continuity joins the freeze beside `oce-api`.
- **Frame continuity** (engine #1239; its design note was merged on 2026-12-19 as engine #1256). Decided by the engine owner: default tolerance a quarter of the period, every verdict reports its margin, and every unknown reads false. The first frame of a new engine is not an unknown: it reads true inside the window of its planned start. A host runs verdict, execute and accept with nothing else touching the engine in between. For Kelva: a frame that starts more than a quarter period late reads discontinuous, so the lateness alarm sits below that; snapshot capture happens on the scan thread after accept; Kelva uses the fixed-phase verdict. The maximum-gap rework is settled: one `reported` tracker for each input that may stay silent for longer than a period (“Late and missed frames”). The node uses the engine’s tracker since the pin advance to 0.13.0 (AIO-625). A resumed instance’s first frame reads discontinuous (a snapshot-time or cadence mismatch counts as a restore). AIO-195.
- **Memory figures** (`docs/benchmarks.md`, one arm64 macOS host; up to 24 B more per table on x86\_64). The 213-block G36 controller: loaded 686,692 B (Checked 702,591 B), seed 612,708 B, each further `RunSeed` child 294,500 B (Checked 310,399 B), of which about 220 KB copies what the seed holds. These replace “no memory figures” above as the admission budget until the board measurement (AIO-200). Owner decision: engine #1262 asks for the child to share that copy.
- **Snapshot cost.** The same controller’s snapshot is 381,071 B; a capture requests 4.4 MB in 12,236 allocations and peaks at 2.1 MB. These figures were measured before engine #1266 changed the snapshot layout; the store issue (AIO-196) measures again on the pinned engine. At the proposed 60 s interval that is about 549 MB a day per instance, so the interval is set from a daily write budget, captures are staggered, and the store issue (AIO-196) sizes it before Ready. Owner decision: engine #1261 asks for a snapshot whose length follows the state, not the repeated block names.
- **Content ids and digests.** Confirming a mapping family in the library (procedure merged as library #297; 41 of its 137 rules have an eligible binding plan at library `37b6f1f4`, up from 22 at `15707e3`) changes bundle digests, not content ids. Neither is the key: deployments key on the program key, the SHA-256 of the CXF source, as above.
- **No stored previous time (engine development, 19 December).** No engine block stores a previous time any more. No output and no content id moves, but the snapshot layout changes, so the advance to the library release that carries engine 0.13.0 (AIO-283) refuses every older snapshot by version and each instance starts fresh, as the update row above already says. Nothing else in this note changes (AIO-196).

### Amendment on device flags

Made on 2026-12-19 by decision of the design lead (AIO-7, AIO-69): the input gate reads the device’s fault flag and holds the input by default; out of service passes with a mark; overridden and in alarm pass and are recorded. A binding may pass the fault flag for one input, with a reason and an approver, or hold on out of service. Live, replay, requalification and the shadow report change together, because they use one gate.

### Amendments on lost time and snapshot tiers

Made on 2026-12-19 in the text above, from the accepted notes on units, locale and time and on the performance budget (AIO-393), and from the engine lead’s reply of the same day. Owner decisions are marked where they stand.

- **A hypervisor pause** is found by the wall clock and is lost time. The note said before that a paused virtual machine is seen as a gap; that holds only when the operating system itself suspends (AIO-361, AIO-405, AIO-406).
- **The frame clock.** Frames are timed on the boot clock, so a settable clock never reaches a frame’s time. Reading the time again after a loss is not enough: the engine lead’s simulation showed that a continuous frame can still be reported after a lost one. So the loss is reported to every frame tracker, and every restart of an instance starts a new one (AIO-195).
- **Two snapshot tiers and compression** replace one tier on the timer, and measured sizes replace the assumed 4 KB. That guess was far below the size of a snapshot as captured, and happens to be near the mean of a compressed one. The 381,071 B controller in the section above is a cooling-only terminal unit. Engine #1261 and #1262 are planned for engine 0.14.0 without a date, and nothing here waits for them (AIO-196).

### Amendments on engine time, restarts and holds

Made on the evening of 2026-12-19 in the text above, from the design lead’s note on engine time and outages and its four addenda; the engine lead checked the restart rules against the library’s rules. The owner’s decision is marked where it stands.

- **Each instance has its own time, from zero.** This replaces the offset between the boot clock and UTC, fixed once per process, which is right for logs and wrong for engine time: a restored engine would have counted the outage as elapsed time (AIO-195).
- **No calendar classes in programs,** except in the eight counter rules. The calendar-anchored time base and the time anchor that survived a fresh start are withdrawn (AIO-196, AIO-198).
- **Fault rules continue only when no reading was missed.** The limit was 60 minutes. While they run, a frame that is not continuous starts them fresh. A fresh rule says “not evaluated: restarted” for its warm-up span, the longest sum along a path to the fault output (AIO-70; an arrival time since 2026-12-20, see below). Each rule has a restart class, and the two daily rules run every slot instead of starting fresh (AIO-196, AIO-198).
- **A hold is an outage of one instance,** of a sequence only once its command lease has ended (see the next section). Restart, hold, suspend and the rebuild after a panic follow one path, but only a restart of the node makes a sequence warm anew (2026-12-23).
- **Snapshots by kind.** Fault rules are captured only at an orderly stop, shadow sequences at an orderly stop and when a hold has lasted as long as the command lease, active sequences also on a timer and on a flash cadence from their share of the write budget (AIO-196, AIO-398).
- **Planned time, and what a late frame does.** A frame carries its planned time only within a quarter period of it, and later than that it runs at its measured time. After a restore the gap checks begin with the reading of the first frame too, which is a new one when the process restarted. A rule’s ready outputs do not replace its warm-up span. Breaks, fresh starts and restores are journaled for replay (AIO-195, AIO-196).
- **Two degrees of lost time.** Only a confirmed loss shortens a lease or an override (AIO-83, AIO-405). The clock profile of a virtual machine is checked while the node runs, not only at start.
- **Readings of the build lead,** confirmed by the design lead on 2026-12-19, except the one on substitutes, which changed (see the next section): where a gap ends, and that it is checked again at the first frame; a confirmed loss counts as part of the gap (added only where the boot clock measures it, 2026-12-23, AIO-683); a fault rule’s snapshot is used once (by the number of the start that wrote it, not by a mark, 2026-12-23, AIO-684); a fault rule does not judge on a substitute; the two daily rules hide the day after any restart, a restored one included (changed on 2026-12-20, see below), and the person who makes such a rule live approves its binding; a late frame never counts as an early one of the next instant; a frame that the engine refused is a reason of its own.
- **The move to engine 0.13.0** is a planned cold start of every instance (AIO-283). Of the library’s 135 rules with a delay or window, 98 have a longest single delay or window of 30 minutes or less, 24 of up to an hour, and 13 a longer one. With the sums along the path the longest wait is 8 days (CHW-0002 and HW-0008). Eight rules change identity: each becomes a new program revision under the same rule id.

### Amendments on holds, substitutes and repeated outages

Made on 2026-12-19 in the text above, from the design lead’s answers to the build lead’s questions. The owner’s decision is marked where it stands.

- **Fault rule inputs take hold only.** A binding to a last good value or a fallback is refused when it is made. The mark “substituted input” leaves fault answers and stays on sequence frames. This replaces the reading that such a rule is bound and then held.
- **A short hold is not an outage of a sequence.** While the time since the last accepted frame is shorter than the command lease, frames are skipped in place and the next one takes one longer step. From the end of the lease the hold is an outage: the state is captured then, and the release restores it with the timers paused. The note said before that every hold is an outage from its first frame.
- **Repeated holds park a sequence** once its budget of paused time is used up (owner). What counts as paused time is the build lead’s reading, confirmed by the design lead on 2026-12-20, as is the wait for a trusted clock after a reboot. The design lead added that the third fresh start after a hold within an hour parks a sequence too (AIO-465).
- **Lost time counts** when the host decides whether a sequence’s claims have lapsed.
- **One more capture to memory** at promotion and at rollback.
- **A sequence’s binding may pass the device’s fault flag,** with a reason and an approver. The note had proposed to refuse that.
- **Flags the node does not know** pass, are recorded, and are journaled at first sight.
- **A refused frame is a sign of a defect.** The first one of a series is an event with the engine’s typed error, and every one is counted for its instance in node health (AIO-70; build lead, 2026-12-19, to be confirmed by the design lead).
- **Daily rules:** what `sample_ok` needs, which points their binding names, and what the placeholder is when there is no good value yet. The engine's recipe path binds both `sample_ok` and `local_day` (engine lead, 2026-12-23, on code identical to 0.13.0). The library's dictionary still marks both rows provisional, and the binder refuses a provisional row, so the two rules wait for library 0.5.0, which is planned to settle the open question (library #306) and then to confirm both rows (library #287), and not for an engine version (AIO-464).

### Amendments after the engine lead’s closing hand-off

Made on 2026-12-20 in the text above, from the engine lead’s closing note of 2026-12-19, read against engine `63613db0`, ontology `a5b766d4` and library `37b6f1f4`. The owner’s decision is marked.

- **Warm-up span by arrival time.** The span is carried as an arrival time along each path, not as a plain sum, so a sampler or a unit delay after a delay counts. For 124 rules of the library it equals the sum used before; HW-0011, VAV-0005 and VFD-0004 were open until the engine lead confirmed how an edge before a moving average counts (2026-12-20, see “Continue or start fresh”). A rule with no figure from parameters alone is refused unless it is on the named list of 13, each tied to its existing handling (AIO-70, AIO-198).
- **A restore keeps a daily rule’s day** under four conditions, answered by the engine lead. The note said before that every restart costs both rules one day’s close (AIO-196).
- **The engine’s tracker after a late frame** (owner, 2026-12-20). A late frame reads not continuous once, and the next frame on time reads continuous. The tracker of `v0.1` is not told about the late frame, so it finds the next one not continuous as well. Kelva drops that second reading, so the live flag is the one that replay computes (engine #1272; AIO-195, AIO-283). What a fault rule that is not a daily rule answers does not change: the run that counts begins at the next frame on time, as in `v0.1`. There the second reading causes that fresh start. Without it the host has to make the start itself, because the late frame was late, and a test has to hold it (AIO-463). A trial showed why it must not begin in the late frame. The delays would start at the time at which that frame ran, and the warm-up span at the planned instant before it: with a first frame 4 s late and a mismatch from the start, AHU-0039 answered clear at 15 s and fault at 20 s.
- **The swap to `oce-cadence`** (AIO-283). Its times are seconds as `f64`, and building a cadence can fail, so it is built at admission with a horizon of about 100 years after `t0`. After a restore a new cadence starts at `t0 = L + T`. Its `locate` gives the nearest instant, not the last one due, so the host stamps a frame with the planned instant only when that instant is the one due; a late frame keeps its measured time, and an error from `locate` raises an alarm, because it means a wrong `t0` or a wrong clock.
- **Memory and snapshots set the limits, not speed.** On a simulated site of 2,866 instances (296 sequences at 1 s, 2,570 fault rules) the engine lead measured 0.12 to 0.16 % of one core for all frames, 205 MB for all instances, a 3 to 4 ms pause of the scan thread for one snapshot of a large controller, and 89 MB for one uncompressed snapshot of all 296 sequences: one-off timings on a laptop, not the board. Until engine 0.14.0 the budgets use those figures. Engine #1262, #1277, #1278 and #1261 are planned to shrink them. A capture stays two steps, taking the state on the scan thread and making the bytes off it, so #1278 fits without a redesign (AIO-196, AIO-393, AIO-398).
- **Closed or planned on the engine side:** #1190 and #1241 are done; the time origin list (#1244) and the hold-back per class (#1276) are planned for engine 0.15.0. A footprint method moved to the 0.19.0 facade pass (#1252).

### Amendment after the Open Control reply's status update

Made on 2026-12-20 in the text above, from the Open Control lead's reply, status read at engine `7d64fbd2`. The tracker (#1271) merged as engine `837b7a63` (pull request #1282); its final names are in “Late and missed frames”, and the stand-in trait follows them. By the Open Control lead's estimate of 2026-12-20, not a commitment: the library's pin-only release (library #310) comes on the frozen 0.13.0 commit, about 23 to 27 December, before the engine tag, about 23 to 28 December; engine 0.14.0 about late January, 0.15.0 about February. Since 2026-12-23 the library plans a release that only advances the engine pin for each engine version: 0.14.0 as library 0.4.1 if 0.4.0 ships first, and 0.15.0 as the one after, so the node does not wait for library 0.7.0 to get either (AIO-284). Engine #1181 (a frame that merges sample instants) is planned for 0.17.0, after event iteration. The host does not wait for it: a frame after a missed sample window already reads not continuous, a fault rule starts fresh there, and a rule runs only at the period its vectors were verified at, so a frame period longer than a sampled block's period cannot be admitted. #1264 is merged (engine #1280): the profile label is `HostTick-v1` again.

- **A seed in the same process comes from the old tracker only** (“Late and missed frames”), after every known loss of time has been reported to it. The note said before that the seed is the read time of the last good sample in the point table. The engine's long search found that this reads continuous across lost time: the tracker forgets its sighting on a loss, and the point table does not. When the old tracker has no sighting, the fresh child waits for a reading after the loss, as it already does after a restart (AIO-463, AIO-283). Replaced on 2026-12-23 (AIO-692): nothing is taken from the old tracker, because only a reading from after the last report of lost time counts in any run and the boot clock leaves a tracker no step to find by itself (“Late and missed frames”).
- **Accept every accepted frame, and never copy a tracker.** A late frame is accepted too; the next frame is made not continuous with a reported break, never by leaving out an accept. The tracker is not `Clone` (AIO-463, AIO-465, AIO-464).
- **The clock check’s allowance** (`ClockCheck::new(allowance_nanos)`, then `lost_time(stamping, second)` for every frame). Kelva stamps with the boot clock, which nobody sets and which runs through a suspend, so the engine needs no check of it; the helper is for the node’s own lost-time check against a second reference, such as a paused virtual machine (AIO-405). There the allowance must lie above the noise of reading the two clocks as one pair, or a good clock is reported for ever, and below half a period less twice the frame jitter (20 s for a 60 s cadence with 5 s of jitter); the frame is stamped from the very reading that was checked. The engine has filed clearer wording as a docs issue.

### Amendment after the Open Control follow-up (engine #1286)

Made on 2026-12-20 in the text above, from the Open Control lead's follow-up note and engine pull request #1286 (open, in a fix round, in engine 0.13.0).

- **A load can reserve more on a new engine.** In checked execution a CDL `Line` block with either limit on now reserves warning space at load: one record plus its class path and a 25-byte message. Outputs, content ids and library rules do not change, and no library rule contains a `Line`, so no fault rule moves; a sequence or a user's routine with a `Line` does. An engine that cannot reserve refuses the load with a typed error. So the memory budget's figure is measured per program revision and engine version (“Memory budget”), the pin advance re-measures before it admits, and a load refused for memory is a refused deployment with the engine's error shown, never a frame failure.
- **A warning can repeat on every frame.** The new warning (`line-support-points-not-increasing`) fires on every frame while a `Line`'s support points do not increase and a limit is on, with no warn-once state. The host counts run-time warnings per instance and code and raises one condition while they continue, never one event per frame. Equal support points still make checked execution refuse the frame (non-finite slope); support points in the wrong order are accepted with the warning. Sequence admission (`sequence-deployment.md`) already refuses a library bundle with load warnings; a run-time warning on a deployed sequence is shown on the instance and in node health.

### Amendment from graph-views.md (AIO-258, 2026-12-21)

Two reads of internal connector values join the scan thread, both with `Engine::watch` and both after accept and any snapshot, never between verdict, execute and accept:

- **Live logic.** While a canvas is subscribed to an instance, its scan thread reads the instance's output connectors at the frame rate or once a second, whichever is slower, and puts them on a bounded queue that keeps only the newest set. A node-wide cap limits the instances read live at once (32 by default, a box setting); each subscription ends with its stream, a missed heartbeat or a lifetime limit. A scan thread over its budget stops live reads before it sheds any instance.
- **The case snapshot.** While a fault rule's instance carries the mark "snapshot wanted", the scan thread reads every output connector in each accepted frame whose fault output is true and attaches the values to the outputs it hands to the fault service. The service keeps only those of the frame it first answers Fault for, and then clears the mark (`graph-views.md`, “The fault case "Why" tab”; `fault-detection.md`; AIO-909).

Replay runs on its own standalone engine on a worker thread, never on a scan thread.

### Amendment from engineering-workflows.md (AIO-1067, 2026-12-22)

**A unit value is an input with no point.** The frame builder takes it from the site revision in force, with quality ok and no age, so no staleness rule applies to it. A publish that changes one takes effect at a frame boundary for every deployment that reads it, and the deployment's record says so. A missing value refuses the start of that deployment, at a restart too. A running one never loses a value or finds it in another kind or unit, since a publish that would do that is refused (AIO-1077).

## Sources, and what was not checked

Read for this note, in `open-control-engine` at `a6f44d6f`: the host responsibilities, complete-frame contract, execution profile, state compatibility, architecture, benchmarks and roadmap documents, the facade’s public surface, and open issues #1190, #1239, #1241 and #1028. Also the accepted command authority and sequence deployment notes, the platform outline, and the boundary proposed by the driver binding thread.

Not checked:

- Nothing was compiled or run. Every engine figure is the engine’s own published observation on an Apple M5.
- No measurement exists on ARM hardware for frame time or memory. The performance budget (AIO-393) gives the budgets in this note their numbers.
- The daily write figures are the engine lead’s arithmetic on measured sizes, not a measurement of a running node.
- Which engine classes depend on absolute model time was not traced in the code.
- Whether every library bundle states one required clock step was not confirmed; the schema shows a clock step on vectors and witnesses.
- systemd is assumed as the service manager; no other was considered.
- The lease length and batch shape are proposals to command authority’s implementation, not yet confirmed by it.
