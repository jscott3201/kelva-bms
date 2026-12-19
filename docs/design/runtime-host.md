# Kelva site node: runtime host design note

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Design note for AIO-7. Accepted by the owner on 2026-12-19 as the baseline for the control runtime. Design only: nothing was built, compiled or measured for it. Engine facts were read in `open-control-engine` at commit `a6f44d6f` (development, 0.13.0). Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

## Summary and recommendation

The engine is a library that turns one complete set of inputs into one set of outputs, and nothing else. It has no clock, no threads, no storage and no fail-safe. The runtime host is the part of the Kelva site node that supplies all of that: it decides when each program runs, what it is fed, where its results go, and what happens when something is lost. It is the nearest thing in Kelva to the control engine inside a building management system (BMS).

The recommended design, in eight points:

1. **One instance per deployment.** Every deployed sequence, every fault rule on every piece of equipment and every shadow copy is one engine instance with its own state. All three kinds run on the same mechanism and differ only in where their outputs go.
2. **A few scan threads, not one thread per instance.** Instances run on a small fixed set of plain operating system threads that never wait on a network or a disk. Each instance belongs to one thread for its whole life. A site with two thousand fault rule instances needs one or two such threads, not two thousand. This departs from the wording of the platform outline; the owner decided it on 2026-12-19.
3. **The host pulls, nothing is pushed in.** At the start of each frame the host copies its bound inputs from the point table, checks their quality and age, converts units, and only then calls the engine. It never calls a driver.
4. **Hold is the only reaction the host chooses by itself.** If an input is not good enough and the binding does not name a substitute, the host does not run the frame. It never invents a value. A held sequence stops renewing its claims, and command authority’s per-point setting decides what the equipment does.
5. **Time is counted, not read.** Each frame gets the time `start + k × period`, driven by the monotonic clock. Wall clock steps cannot reach a program. Missed frames are never replayed.
6. **Outputs leave as data.** After an accepted frame the outputs go to command authority as lease renewals (active sequence), to the divergence recorder (shadow) or to the fault service (fault rule). A frame is never run twice to retry a delivery.
7. **State is saved on a timer and trusted only when fresh.** Engine snapshots are written with a signed envelope, to memory on a timer and to flash no more often than a daily write budget allows. After a restart an instance continues from its snapshot only if the gap is short; otherwise it starts fresh and says so.
8. **A fault stays inside its instance.** A refused frame, a numeric fault or a panic parks one instance. Only a hung scan thread takes the process down, and the supervisor restarts it.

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

Out of scope: how a point is bound and polled (AIO-8), how a claim is arbitrated and written (AIO-15), the deployment lifecycle and its records (AIO-31), how fault results become alarms (AIO-16, AIO-10), and the choice of pilot hardware (AIO-21).

## Process and thread model

### One process

The site node is one process. AIO-7 asks whether there should be one host per site, one per controller, or both. The answer for the first release is one per site node. The same binary can later run on a smaller box beside one air handler, because nothing in the design assumes a size; that is a packaging question for the hardware horizon, not a second design.

The process is started and restarted by the operating system’s service manager (systemd on Linux), which also runs a watchdog: the node must report in every few seconds or it is killed and started again. Command authority already relies on this fast restart for its start-up sweep.

### Threads

| Thread | Count | What runs there | May it block |
| --- | --- | --- | --- |
| Async workers (tokio) | By core count | Drivers, the API, command authority, alarms, histories, schedules | On the network, yes |
| Scan threads | 1 by default, more by configuration | Engine instances: gate inputs, run the frame, hand off outputs | Never. No network, no disk, no waiting on another thread |
| Loader | 1 | Reading and checking a program, building the engine, restoring a snapshot | Yes |
| State writer | 1 | Writing snapshots and run records to disk | Yes |
| Watchdog | 1 | Checks that each scan thread is still making progress | No |

The engine handle can be moved between threads (the engine states and compile-checks that it is `Send + Sync`), so the loader builds an instance and hands it to a scan thread ready to run. Loading a large Guideline 36 controller took 2 to 3 ms on a desktop processor in the engine’s own measurements, and far longer than a frame; keeping it off the scan thread means admitting a deployment never delays a running one.

### Why not one thread per instance

The platform outline says the engine runs on a dedicated synchronous thread per instance. Read literally, that is one operating system thread for each deployment. The library has 137 fault rules, and a school with 200 terminal units and a dozen air handlers will run a few thousand instances. The work itself is tiny: the engine’s measurements give about 2.5 microseconds for a 213-block Guideline 36 controller and under 0.2 microseconds for a small graph, per frame, on an Apple M5. Even at ten times that on a small ARM board, two thousand instances at one frame a second use a few percent of one core.

So the threads would not be buying speed. They would cost memory for stacks, thousands of wake-ups a second, and no control over the order in which instances run. What the outline’s wording protects is real and is kept: the engine never runs inside the async runtime, an instance is never touched by two threads, and a slow instance cannot stall a driver.

| Option | For | Against |
| --- | --- | --- |
| A few scan threads, each instance pinned to one (recommended) | Bounded memory, predictable order, one place to measure load, simple watchdog | A panic or overrun in one instance delays its neighbours on that thread for that frame |
| One thread per instance | Strongest isolation between instances | Thousands of threads on a small board; load is hard to bound; no gain in throughput |
| Run frames on the async workers | No extra threads | A long frame stalls drivers; breaks the engine’s synchronous posture; rejected |
| A separate process for the runtime | A runtime crash cannot take the drivers down | Two programs to install and keep in step, and every input and output crosses a process boundary; against the one-binary decision |

Instances are assigned to a scan thread by equipment, so all the instances for one air handler run on the same thread in a fixed order.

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
| Loading | The loader is building the engine or restoring its snapshot | No | No |
| Warming | Built, waiting for every required input to have been good at least once since the node started | No | No |
| Running | Frames are accepted on schedule | Yes | Yes, if active |
| Holding | A frame is due but the input gate or the engine refused it | No | No |
| Parked | Stopped after a fault that needs a person, or by a person | No | No |
| Retired | Removed; engine dropped, interest in its points withdrawn | No | No |

Holding is entered and left automatically, frame by frame. Parked is left only by a person or by a new deployment action. Each change of state is recorded with its reason and is visible through the API, so “why is this sequence not running” always has an answer. These are instance states: runtime facts, never published. The deployment mode (shadow, active, retired) is configured and changes only through a published revision (AIO-31, AIO-17). A site model change edits neither: fault rules and shadows run on, flagged, and the publisher chooses hold or run for each active sequence (owner decision on AIO-9).

Warming has a time limit, by default five minutes. An instance that cannot gather its inputs in that time is reported as unable to start and keeps trying; it does not run on partial data.

### Scheduling

Each instance has a period from a closed set: 1, 2, 5, 10, 15, 30 or 60 seconds. Fault rule deployments may also run at 150, 180 or 300 seconds, the ticks some library rules are verified at (amendment agreed with the fault detection note, AIO-16); sequences keep the original set. Nothing faster than one second in the first release. The period is part of the deployment, because it is part of the evidence: a fault rule’s vectors were verified at a stated clock step, and several block classes behave differently at another step. A sequence will usually run at 1 to 5 seconds and a fault rule at the step its bundle was verified at.

Each scan thread keeps a list of what is due, ordered by time. Instances with the same period are spread across the period by a fixed offset derived from the deployment’s identity, so a thousand 60-second rules do not all run in the same millisecond. The offset is stored in the run record, so a replay uses the same one.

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

The host uses the engine’s position-indexed entry, which takes inputs as a plain list in a fixed order resolved once at load, and which the engine tests to allocate no memory on an accepted frame. When a person or a deployment asks for a capture, the host switches that instance to the engine’s named entry, which returns a retained receipt and a replay record at the cost of a few allocations per frame.

### The time a program sees

The engine never reads a clock. The host gives each frame a time in seconds, and the engine’s documentation is specific about what that time must look like: it must never go backwards, and each instant must be the nearest representable value to `start + k × period`. A clock made by adding the period each frame drifts enough to make a pulse or a long delay fire a frame late, and a clock taken from real time with a millisecond of jitter makes sampled blocks merge or skip samples.

So the host counts frames:

- Each run of an instance has a start, recorded once in its run record as a UTC instant and a model time.
- “Monotonic clock” in this note means the boot clock (`CLOCK_BOOTTIME` on Linux), which the clock port gives. Nobody sets it and it runs through a suspend. Frames are stamped from it, with its offset to UTC fixed once per process.
- Frame `k` is due when the monotonic clock reads `start + k × period`, and the program is told exactly that time, whatever the scan thread’s lateness was.
- The wall clock is used only to label results for history and audit. A step in the wall clock, from a time sync or a person, changes labels and nothing else, with one exception: a forward jump that the monotonic clock did not see is treated as lost time (see below). A frame record carries both its nominal instant and its wall label, so history and replay can align on the instant the program saw.

Whether model time starts at zero or follows the calendar is a property of the program revision. Most programs only measure durations and run from zero. A program that uses a calendar-dependent class needs calendar time, and the note lists that as a point to check with the engine before the first such program is deployed.

### Late and missed frames

| What happened | What the host does |
| --- | --- |
| The frame ran late, but before the next one was due | Runs it with its nominal time. The program cannot tell |
| One or more frames were missed (the gate held, the thread was busy, the node was suspended) | Skips them. The next frame runs with its own nominal time, so the program sees one longer step. The frame-continuity input is false for that frame |
| The gap is longer than the instance’s continuation limit | The instance starts fresh: a new engine from the seed, back to Warming. See the restart section |

Missed frames are never replayed. The engine’s documentation says the same in its own words: supply the next real observation on the same time base and do not insert catch-up frames. The cost is that a timer or an integrator takes the whole gap in one step, which is why there is a limit beyond which state is dropped instead.

Frame continuity is an ordinary Boolean input, true when no scheduled frame was missed since the previous one. The engine’s owner has already decided that a host supplies it (engine issue #1239). Programs that care, such as a fault rule counting over a window, declare the input; programs that do not are unaffected.

Gaps are measured on the boot clock, which nobody sets and which keeps counting while the operating system is suspended. A suspended machine is seen as a gap and not as an instant.

**Lost time.** A hypervisor can pause a virtual machine, and then no clock inside it counts: after an hour’s pause every age would read a few seconds. The node finds such a pause when the wall clock is corrected. The clock port compares how far the two clocks moved, and when wall time went forward by more than a limit that the boot clock did not see, it reports *time lost*, with the amount. The limit is a site setting, 2 seconds by default. A person who sets the clock forward triggers it too, which errs on the safe side. A step back is not lost time; the existing clock event covers it. Lost time is a gap everywhere (decided 2026-12-19, AIO-361; built in AIO-405):

- Every latest value is stale until it is read again, which means read after the loss was reported. A sample that was read before the loss and arrives after it does not count, however young its age looks on the boot clock. The age of a value from before the loss is unknown, so the value is not usable, and a last good value that a binding put in its place ends as well.
- The frame tracker starts again and the next frame reads not continuous. An instance starts fresh when the loss is longer than its continuation limit.
- Every lease and timed override also carries a wall-clock end, and ends at whichever comes first. From the moment the wall clock is corrected, no lease is longer than it was granted. Between the end of the pause and that correction nothing inside the machine can tell, which is why the correction has to come fast (next paragraph).
- Alarm delays start again from the next read.
- The journal records a clock event with the amount.

**A virtual machine must be able to tell.** A pause is found only if something corrects the guest’s wall clock afterwards. On a virtual machine the install profile adds a time reference from the host (the KVM clock `ptp_kvm` as a chrony `refclock`, or the hypervisor’s guest time service) and lets chrony step the clock at any time (`makestep 1 -1`; AIO-406). The node checks for that profile when it starts on a virtual machine. Without it the node refuses automation writes, raises a High node alarm, and shows the clock as unproven. Automation here is every level except a person’s: Demand, Agent, Request, Sequence and Schedule. New claims and renewals are refused; a release or an expiry always goes ahead. Reading goes on, and so do a person’s writes. “Unproven” stands beside the clock trust state and does not change it: a clock can be trusted, because it is synchronised, and still be unproven. A site setting lifts the refusal only with a named approver, and that is journaled (decided 2026-12-19, owner).

## How the host consumes driver values

### The boundary with the driver layer

Worked out with the driver binding thread (AIO-8) through the coordinator on 2026-12-19. Points 1 to 4 and 6 are its proposal, accepted here; points 5, 8 and the refusal in 7 are additions from this note, which that thread accepted. Its draft is the [driver binding note](driver-binding.md).

1. The host never calls a driver and never subscribes to one. Drivers push samples into one in-memory point table; the host reads that table.
2. At the start of each frame the host takes a copy of the instance’s bound inputs: value, quality (ok, stale, bad, down, disabled, never read, with the cause of bad beside it), device status flags kept apart from quality, and age on the monotonic clock. Nothing is pushed into a scan thread, so a burst of change-of-value traffic cannot back up into the engine.
3. The driver layer decides when a point is stale, from a stale-after tied to how the point is refreshed. The host decides what a program sees for an input that is not ok. The driver layer never substitutes a value.
4. Values stay in the point’s own unit. The binding carries the conversion to the input’s unit, from a closed list, and the host applies it at the copy. A kind or unit mismatch is refused when the binding is made, not at run time.
5. A binding may set a stricter maximum age for one program input than the point’s own stale-after. It can tighten and never loosen.
6. A binding names a stable point id, never a protocol address. A replaced device suspends its bindings until a person confirms; to the host a suspended binding is an input that is not ok.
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

By default only the device’s fault flag fails the gate. Out of service, overridden and in alarm pass. Every flag on an input is recorded with the frame, and a frame that ran with an out of service input carries that mark to the fault service with the substitution and continuity marks. Two settings on each input change the default:

- `device_fault = pass`, with a reason and the person who approved it, as for a fallback value. It is meant for a fault rule whose job is to judge that sensor. A sequence has no such job, so a sequence’s binding cannot set it (proposed).
- `out_of_service = hold`, for an input that must not be forced.

An input held for a flag gives the frame the reason “input held” and the cause “device reports fault” or “device reports out of service”. When both flags are set, the fault flag decides. A flag never changes the point’s quality: quality is the node’s judgement, the flag is the device’s statement, and the gate is what reads it.

Every substitution is counted, recorded with the frame, and shown on the instance. Where the program declares a quality input for a signal, the host sets it, so the program itself can react. A plausible value that the sensor never reported is exactly what the engine’s refusal exists to prevent, so the host never substitutes a range limit or a type default. This is the one input gate: no other note adds checks of its own. Rate and skew checks are optional binding policy where a routine needs them. History stores quality and device flags as separate fields, and replay, requalification and the shadow divergence report use this gate byte for byte (AIO-55, AIO-62).

### Inputs the host supplies

Some inputs have no building point behind them. The binding marks them as host-provided: frame continuity, per-input quality flags, and the period itself where a program asks for it. They are also written to the point table as published points (AIO-194), so history and the workspace see what the program saw. For a time-to-next-change input, the schedule service publishes the instant of the next change and a beyond-horizon value with quality ok, and the host turns the instant into seconds at frame time; a sequence never holds over a long holiday for want of a countdown (AIO-56).

### The first frame after a start

After the node starts, every point is “never read” until its first sample arrives, or “down” once its device is found not to answer. An instance stays in Warming, and runs no frame, until every required input has passed the gate at least once. Last-good and fallback reactions do not count toward that: a program does not start on substitutes alone.

## Where outputs go

The engine has no write-back and no delivery step. An accepted frame returns its outputs, and from there on they are the host’s. The engine’s documentation adds one rule that shapes everything here: never run a frame again to retry a delivery, because running it again advances state again.

### Active sequences

The boundary with command authority was agreed in the accepted notes (AIO-15, AIO-31) and is not changed here. The host’s side of it:

- After each accepted frame the host sends one batch per instance: the deployment, the program key, the binding revision, the frame’s nominal instant, the frame number and each output’s value.
- The batch is what renews the deployment’s leases. Command authority writes to a device only when a value has changed past the point’s deadband and minimum interval.
- The lease is proposed as three periods, and never less than ten seconds, so one late frame does not drop a claim and three missed frames do. This is an unmeasured proposal: the accepted command authority note asks only for a short lease and fixes no length, and the figure is set when both sides are built.
- If the host holds, parks or stops an instance, it sends nothing. The leases run out and each point follows its behaviour on loss, set in command authority. The host does not choose a safe value.
- If the queue to command authority is full, the batch is dropped and counted. That is a missed renewal, which is the safe direction.
- A claim refused for bounds comes back as a deployment fault and is shown on the instance. The instance keeps running; repeated refusals park it. A refused or failed write is a recorded outcome, not a change of deployment state; holding a deployment is a person’s or the host’s act, never the result of one write.

### Shadow sequences

The same batch goes to the divergence recorder instead. Each deployment output, shadow or active, is a published point (AIO-194) whose id survives revisions of the same deployment, so its history is one series and can be trended beside the live values it would have replaced. There is no per-frame receipt: inputs come from history, and full frames are kept only on capture.

### Fault rules

Outputs go to the fault service with the frame time and three marks: substituted input, not continuous, out of service input. A fault raised on substituted or forced data can so be told from one raised on measured data. Fault outputs never reach command authority.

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
| Memory | A file system in memory, under `/run/kelva` | On the timer below | A restart of the process, not of the machine |
| Flash | The node store, the one SQLite file the node’s crates share | At every orderly stop, and between stops as often as the daily write budget allows | A power cut |

Both tiers hold the same record:

| Field | Why |
| --- | --- |
| Deployment, program key (SHA-256 of the CXF source), binding revision (bn\_ id); the engine content id beside them as an attribute | The snapshot belongs to exactly this instance |
| Engine version (three numbers) and node build | Tells before decoding which snapshots this build will refuse |
| Frame number, model time, UTC at capture, the run’s start | Places the snapshot on the run’s time base and gives its age |
| A generation counter per deployment | Only the newest is ever restored |
| The engine’s bytes, compressed with zstd at level 3 | Never edited or migrated: they restore to exactly the bytes the engine gave. The decompressed size is capped at 64 MiB, the engine’s own limit. The cap is checked while decompressing, and a larger one is refused with a typed error |
| A keyed hash over all of the above | Detects a mixed-up or altered row |

The key lives in the node’s key store. This protects against corruption and mix-ups, not against someone with full control of the machine; nothing on the box can.

The scan thread takes the snapshot between two frames and passes the bytes to the state writer, which compresses, seals and stores them. It does not wait for the disk.

### How often

The timer writes the memory tier. The last column names what also writes the flash tier.

| Instance | Interval in memory | Also, to flash |
| --- | --- | --- |
| Active sequence | 60 s | Before promotion, rollback and planned shutdown |
| Shadow sequence | 60 s | Before promotion and planned shutdown |
| Fault rule | 15 min | Before planned shutdown |

Between orderly stops the flash tier is written at the shortest interval that keeps the node’s writes inside its daily budget. The node works that interval out from its own load and shows it. Many snapshots go into one write, because flash wears by the block and not by the byte. Captures are spread over the instances, so that their memory peaks do not coincide. All of this is configuration.

Sizes, as the engine measured them at its commit `377524cf`, which is newer than the one this node pins:

| | Median | Mean | Largest |
| --- | --- | --- | --- |
| Fault rules, as captured | 10.0 KB | 26.6 KB | 544 KB |
| Fault rules, compressed | 1.1 KB | 4.0 KB | 106 KB |
| Guideline 36 programs, as captured | 19.7 KB | 51.6 KB | 483 KB |
| Guideline 36 programs, compressed | 1.7 KB | 3.9 KB | 39 KB |

Five fault rules stay large when compressed, at 53 to 106 KB, and get a longer interval in both tiers: HW-0011, VFD-0004, AHU-0022, VAV-0005 and SYS-0006. There is no figure for an air handler controller yet. The sizes at the pinned library, on 64-bit ARM, are AIO-398.

### Start-up

The order follows the restore procedure in the engine’s host documentation.

1. Nothing is written to equipment. Command authority holds sequence claims in its start-up grace period and has not yet renewed anything.
2. For each deployment the loader reads the newest snapshot of the two tiers and verifies its hash, deployment, revisions, engine version and age before decoding anything.
3. It builds a fresh engine from the exact program revision and restores the state before any frame runs.
4. The instance enters Warming and waits for real inputs. Stored input values are not trusted; the drivers must deliver fresh samples.
5. The first frame’s time is the snapshot’s model time plus the real time that has passed, placed on the run’s frame grid. The frame-continuity input is false.
6. The first accepted frame renews the deployment’s leases, and writes resume.

If the engine refuses a snapshot for any reason, the host does not patch or retry it. The instance starts fresh and the refusal is recorded with its cause.

### Continue or start fresh

State that is too old is worse than no state: a controller would resume with an integrator wound for conditions from an hour ago. Each deployment has a continuation limit, proposed as 5 minutes for sequences and 60 minutes for fault rules. The same limit applies to a restart and to a long hold while running.

| Situation | What the instance does |
| --- | --- |
| Snapshot age plus downtime is inside the limit | Restores and continues, with one long step and continuity false |
| Outside the limit, or no valid snapshot | Starts fresh. After a power cut only the flash tier is left, so this is the usual case when its interval is longer than the limit |
| The wall clock cannot be trusted after the restart, so the downtime is unknown | Starts fresh. One clock trust gate (AIO-83) decides whether the clock is trusted. Command authority releases leased claims in the same case, except Schedule claims, which hold 60 minutes (AIO-56) |
| The engine version changed in a node update | Starts fresh. Every snapshot is refused by version; this is the requalification pass of the deployment note. Instances restart in order: active sequences, then fault rules, then shadows, each keeping its time anchor. Decided 2026-12-19 (AIO-64): a requalified active sequence whose vectors and last-day replay give the same outputs returns to active once warmed, with the named person’s update confirmation as the act; any changed output sends it to shadow |

A fresh start of an active sequence is recorded and raised as an event, because the equipment may see a step. A deployment may set a settling time during which its outputs are withheld after a fresh start; the default is none. This is the one warm-up field: the sequence deployment note’s warm-up refers to it, and command authority’s start-up grace lasts until the instance leaves Warming, bounded by the warming limit.

### Planned shutdown

Scheduling stops, every instance is snapshotted, the writer flushes them to the flash tier, and command authority releases automation claims at its own pace, as its note describes.

## Resource limits on ARM

No hardware has been chosen (AIO-21). This section assumes a 64-bit ARM board with four cores, 2 to 8 GB of memory and eMMC or SSD storage, running Linux, and it sets rules that hold on that class and on a server. None of the figures below was measured on ARM hardware.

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

**Processor budget.** The scan threads together may use half of one core at the site’s design load. The host measures every instance’s frame time, keeps a running mean and a maximum, and adds up cost divided by period for each scan thread. A new deployment that would take a thread past its budget is refused at admission with the numbers shown.

**Memory budget.** A ceiling on the memory the runtime may hold, set from the board’s size. Until the engine can report an instance’s footprint, the host measures it once per program revision on the loader thread and multiplies. A deployment that would pass the ceiling is refused at admission. Running out of memory is never discovered by a running frame.

**No allocation on the scan path.** Input copies, output batches and the due list use buffers sized at admission. Capture mode is the stated exception.

**Storage wear.** The node has a daily write budget, which snapshots share with history and the journal: 1 GB of logical writes a day for the smallest class of box (AIO-393). Snapshots on their timers alone would break it. Compressed, 2,000 fault rules at 15 minutes are about 0.8 GB a day, and 200 sequences at 60 seconds about 1.1 GB a day, which is a low estimate because many of the measured programs are parts of a controller. Uncompressed they are 5.1 and 14.9 GB. So the timers write to memory, and the budget sets how often flash is written. A deployment that would break the budget is refused at admission, like one that breaks the processor or memory budget.

**Scheduling class.** The scan threads run at normal priority by default. With one-second periods and leases three periods long, the node does not need a real-time kernel. A raised priority is a configuration option for a busy board, not a requirement.

**Shedding.** When a scan thread overruns its budget for a sustained time, the host raises an event and sheds in a fixed order: shadow sequences first, then fault rules, and never an active sequence. A shed instance is Parked with that reason and returns only when a person or the load allows.

**Start-up.** Each program revision is loaded once and seeded, so start-up cost follows the number of distinct programs, a few hundred at most, not the number of instances.

## Failure handling

The rule behind every row: a failure stops renewals, and a stopped renewal lets go. The host never drives equipment toward a value of its own choosing. That is command authority’s per-point setting, and beneath it the field controller’s own logic.

| What fails | What the host does | What the equipment sees |
| --- | --- | --- |
| An input is stale, down, out of range or not finite, or its device reports a fault | Applies the binding’s reaction. With Hold, the frame is not run and the instance is Holding | Leases lapse after three periods; each point follows its behaviour on loss |
| The engine refuses the frame (type, domain, time) | No state changed. Holding; retried at the next period with new inputs | Same |
| A numeric fault inside the frame | Checked mode discards the frame and keeps the previous state. Holding; the fault names the block | Same |
| The same refusal persists | After a set number of consecutive refusals or a set time, the instance is Parked and an alarm is raised | Same, until a person acts |
| A panic inside a frame | Caught at the instance boundary. The engine marks itself unusable, so the host drops it, records the inputs of that frame, and rebuilds once from the last snapshot. A second panic within an hour parks the instance | Same |
| A frame takes longer than its period | Counted as an overrun; later frames are skipped, not queued. Sustained overrun triggers shedding | Nothing, unless three frames in a row are lost |
| A scan thread stops making progress | The watchdog stops reporting to the service manager. The process is killed and restarted | Leases lapse during the restart; the start-up sweep and grace period apply |
| The output queue is full | The batch is dropped and counted. The frame is not run again | A missed renewal |
| Command authority refuses a claim for bounds | Shown as a deployment fault. Repeated refusals park the instance | The refused value is never written |
| Storage for snapshots fails, in either tier | An alarm is raised, and snapshots go on in the tier that works. Frames continue from memory | Nothing now. A restart uses the newest snapshot that is left, inside the continuation limit, and otherwise starts fresh |
| The wall clock steps, back or within the lost time limit | Nothing. Scheduling and model time use the monotonic clock | Nothing |
| The machine is suspended and resumes | Seen as a gap. Short: continue with continuity false. Long: start fresh | Leases will have lapsed |
| The hypervisor pauses the machine and resumes it | Not seen until the wall clock is corrected; then it is lost time. Values are stale until read again and the frame is not continuous. A loss longer than the continuation limit: start fresh | Leases end at the wall-clock end they carry. On a virtual machine without the clock profile, automation writes are refused from the start |
| Memory runs out | Admission refuses before this point. If it happens anyway the process aborts and is restarted | As for a restart |
| The node loses power | Nothing can be done until it is back. Command authority’s note covers this as the hard stop | Values stay in their priority slots until restart |

### What the host records

For each instance: its state and the reason for the last change, frames accepted, held and skipped, substitutions by input, frame time mean and maximum, the last refusal, the age of the last snapshot. These are points and API fields, so the workspace, an alarm rule and an agent all read the same facts.

When a frame panics or is refused for a numeric fault, the host keeps the inputs of that frame. Together with the last snapshot they reproduce the fault on a desk, and they are what an engine bug report needs.

### What the host does not promise

A held sequence is not a safe building. If the field controller’s own logic is not safe when released, no host can make it so. That is why the deployment and command authority notes require a fallback on the device before automation may drive an output directly.

## AI off and AI on

The host is the same with AI off and with AI on. It runs deterministic programs on a clock, and no agent is in the frame path.

With AI on, an agent reads what the host records (instance state, hold reasons, substitutions, overruns) through the API, and can propose a deployment or a binding change. It cannot promote, cannot change a period or a continuation limit on a running deployment, and cannot reach a scan thread. With AI off, the same facts are on the workspace for a person.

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
| open-control-engine | Open issue #1190: a helper that turns a frame count and a period into the nominal instant | Nothing new. The host depends on it and would otherwise carry its own copy of the rule |
| open-control-engine | Open issue #1239: frame continuity as a host-supplied input, with a helper that computes the flag | Nothing new. The host depends on it |
| open-control-engine | Benchmarks report frame and load time on one desktop processor. Memory per instance, snapshot size and snapshot cost are not reported | New: add those three to the observation harness and run it on the native 64-bit ARM runner; and a way for a host to read an engine’s memory footprint, or a documented bound, for admission |
| open-control-engine | Model time is host-supplied seconds. The documentation does not say which classes read absolute time or what origin they expect | New, documentation only: list the classes whose result depends on absolute model time and state the origin each assumes |
| open-control-engine | Open issue #1241: which leverage crates a host may link | Nothing new. The host would use `oce-replay` to reproduce a recorded fault |
| open-control-engine | Position-indexed frames, run seeds, checked mode, snapshots with version and target checks, replay records, a thread-safe handle | Nothing |
| open-control-library | Vectors and witnesses carry a clock step | Nothing now. AIO-16 should confirm that every bundle states the step a host must run it at |
| rusty-bacnet, rusty-modbus, rusty-haystack | Not touched by the host | Nothing. The host has no driver dependency at all |

### What the engine and library review changes here

The engine and library side reviewed four related issues on 2026-12-19. Three of its points shape the host.

- **Leverage crates are outside the 1.0 freeze** (owner decision). A host may pin them by commit at its own risk, and must pin one commit for the whole set. So the scan path uses `oce-api` only, which is the surface that freezes. `oce-replay`, `oce-bind` and the others are used off the scan path, behind one module of the host, at the same commit as the engine pin.
- **Bundle digests move while content ids do not.** Confirming a mapping in the library changes a bundle’s bytes, so its registry digest changes even though the program is the same. The host keys instances, snapshots and run records on the program key, the SHA-256 of the program’s CXF source (AIO-17), never on a bundle digest. The engine content id and engine version are attributes, shown and checked but never used to look anything up, because a bare content id can change meaning across an engine pin advance. A new bundle digest with the same source is the same program revision and needs no restart.
- **Hand binding is the common path for now.** At library `37b6f1f4`, 41 of 137 fault rules have an eligible plan, and outputs are bound by hand in the first version. The host therefore treats a manual binding exactly as a binder-made one, and its “unable to start” and hold reasons name the input, because a wrong hand binding will show up first as an instance that never leaves Warming.

What this asks of other platform notes:

- **AIO-8, driver binding:** the nine-point boundary above.
- **AIO-15, command authority:** nothing changes in the accepted note. The lease length (three periods, at least ten seconds) and the shape of the output batch stay proposals until implementation.
- **AIO-31, sequence deployment:** carry the period, the continuation limit, the settling time and the “always starts fresh” mark on the deployment record.
- **AIO-16, fault detection:** accept the substitution, continuity and out of service marks with each fault output.
- **AIO-21, hardware:** storage must tolerate the daily write budget of its class, 1 GB of logical writes a day on the smallest (AIO-393).

## Owner decisions needed

Brought one at a time as decision cards, in this order. The status column shows which are answered.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Do engine instances share a few scan threads, or does each get its own thread? | A few shared scan threads, each instance pinned to one | Decided 2026-12-19, as recommended |
| 2 | After a restart or a long hold, when does an instance continue from saved state and when does it start fresh? | Continue inside a limit set per deployment (default 5 minutes for sequences, 60 for fault rules); otherwise start fresh and raise an event | Decided 2026-12-19, as recommended |
| 3 | May an input of an active sequence be substituted (last good value or a fallback) when it goes bad, or must the sequence always hold? | Allowed only where the binding names the substitute and a person approved it with the binding; hold is the default | Decided 2026-12-19, as recommended |
| 4 | When the node is overloaded, what is shed first? | Shadow sequences, then fault rules, never an active sequence; every shed instance is reported | Decided 2026-12-19, as recommended |
| 5 | May the two new engine items be filed as public issues in OCE? | Yes, technical text only, as with the earlier follow-ups | Decided 2026-12-19: file both. Filed as OCE-1223 and OCE-1224 |

## Follow-up issues this note creates

The two engine items were filed on 2026-12-19 after the owner’s approval. The two platform items wait for AIO-21 and AIO-20.

- [Engine #1243](https://github.com/jscott3201/open-control-engine/issues/1243), filed: observations for memory per instance, snapshot size and snapshot cost on 64-bit ARM, and a readable footprint.
- [Engine #1244](https://github.com/jscott3201/open-control-engine/issues/1244), filed: documentation of classes that depend on absolute model time.
- AIO: a measurement pass on the chosen board once AIO-21 names it (frame time tail, memory, snapshot size, start-up time).
- AIO: implementation issues for `kelva-runtime`, cut in AIO-20.

## Follow-up after the engine’s review (2026-12-19)

The engine side reviewed both new issues (OCE-1223 is GitHub #1243, OCE-1224 is GitHub #1244) after this note was accepted. Its owner decisions change three things here. Where this section and the text above differ, this section holds.

**No footprint method yet.** #1243 keeps only the published byte figures: a loaded engine, one child engine, snapshot length and allocations per capture. A way for a host to read an engine’s footprint becomes a separate design-note-first issue in the engine’s 0.14.0 facade pass. The host is not designed against such a method. For the memory budget it uses what exists today: the load-retained and load-peak byte columns in the engine’s benchmarks and the test census of the bytes a child engine adds beside the shared graph, plus its own one-time measurement per program revision.

**No ARM timing from the engine for now.** Byte counts are the same on any 64-bit target and are published first. Frame timing on ARM waits for target hardware, because the hosted ARM runner is a shared virtual machine and would not represent a device. The measurement pass on the chosen board (after AIO-21) is therefore the only source of ARM timing, and the processor budget stays a rule without numbers until then.

**Time base by class kind.** The engine will add a per-class catalog field with three kinds, design note first. The class lists below were read from class names and are not yet verified per implementation.

| Kind | Classes (unverified) | What the host does |
| --- | --- | --- |
| Calendar origin | CalendarTime, CivilTime | Needs a calendar-anchored time base. Wrong on a clock that starts at zero |
| Parameter-anchored | Sources.Pulse, SampleTrigger, TimeTable, Sources.Ramp, Sources.Sin and the sampled Discrete classes | Either clock works, but moving the origin changes the meaning. Treated as calendar-anchored |
| Differences only | The timers and dwell classes | A clock from zero is fine |

Until the field lands, the rule is: a program that contains any class of the first two kinds runs on a stable, calendar-anchored time base, and a live time base is never re-based. Two consequences for the design above:

- The time base kind is decided per program revision at admission from its class list. If the host cannot tell, it uses the calendar-anchored base.
- A fresh start of such a program keeps the same calendar anchor; only state is dropped. A restore continues on the snapshot’s own time base and never shifts it. Instants are still formed as `anchor + k × period`, never by adding the period.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C), the data flow review (DF) and the loose ends doc. No owner decision of this note was changed.

1. Program key: instances, snapshots, run records and output batches cite the SHA-256 of the CXF source (AIO-17); content id and engine version are attributes only (DF1; AIO-196, AIO-198).
2. A binding revision is a minted bn\_ id, immutable, holding the whole input map (DF2).
3. Quality uses “bad” with its cause, not “fault”; device flags stay apart from quality; replay uses this gate byte for byte (DF6, DF9; AIO-62).
4. One input gate, this note’s: the binding range narrows the point range and never widens it; rate and skew are optional binding policy (DF7).
5. Schedule countdown inputs arrive as a next-change instant and a beyond-horizon value; the host converts to seconds at frame time (DF8; AIO-91).
6. A frame record carries its nominal instant and its wall label (DF10).
7. Deployment mode (configured) is separate from instance state (runtime); site model changes follow the AIO-9 decision (DF12).
8. Outputs are published points whose id survives revisions; no per-frame receipt (DF13; AIO-130, AIO-194).
9. A refused or failed write is a recorded outcome; repeated refusals park; holding a deployment is a person’s or the host’s act (C1; AIO-199).
10. Untrusted clock: one clock trust gate; sequences start fresh, Schedule claims hold 60 minutes (C2; AIO-83).
11. Settling time is the one warm-up field; command authority’s grace lasts until Warming ends (C8).
12. Requalification restart order and kept time anchor; a requalified active sequence with the same outputs writes again once warmed, on the update confirmation, and a changed one goes to shadow (decided 2026-12-19, loose ends question 4; AIO-64, built in AIO-223).
13. Fault rule deployments may also run at 150, 180 or 300 s (amendment agreed with AIO-16 and recorded on AIO-7; it had not been written into this note).
14. Snapshots live in the one node store SQLite file (loose ends; AIO-79). Since the afternoon of 2026-12-19 that is the flash tier; see the last section of amendments.

### Amendments after the engine team’s review

Made on 2026-12-19 from the engine lead’s review, checked against engine `707105d9` and library `86cc2ac`. Owner decisions are marked.

- **Pinning.** The node takes its engine commit from the library’s `ENGINE_PIN` and pins `oce-api` and every leverage crate at that exact `rev`, never a tag or branch: Cargo treats a tag and its commit as two sources and builds `oce-api` twice (`docs/facade-contracts.md`, “Crates a host may link”; AIO-75).
- **Leverage crates.** All stay outside the 1.0 freeze except one: the new `no_std` frame cadence crate that computes frame continuity joins the freeze beside `oce-api`.
- **Frame continuity** (engine #1239; its design note is not approved yet). Decided by the engine owner: default tolerance a quarter of the period, every verdict reports its margin, and every unknown reads false. A host runs verdict, execute and accept with nothing else touching the engine in between. For Kelva: a frame that starts more than a quarter period late reads discontinuous, so the lateness alarm sits below that; snapshot capture happens on the scan thread after accept; Kelva uses the fixed-phase verdict and does not build against the maximum-gap mode, which is being reworked. A resumed instance’s first frame reads discontinuous (a snapshot-time or cadence mismatch counts as a restore). AIO-195.
- **Memory figures** (`docs/benchmarks.md`, one arm64 macOS host; up to 24 B more per table on x86\_64). The 213-block G36 controller: loaded 686,692 B (Checked 702,591 B), seed 612,708 B, each further `RunSeed` child 294,500 B (Checked 310,399 B), of which about 220 KB copies what the seed holds. These replace “no memory figures” above as the admission budget until the board measurement (AIO-200). Owner decision: engine #1262 asks for the child to share that copy.
- **Snapshot cost.** The same controller’s snapshot is 381,071 B; a capture requests 4.4 MB in 12,236 allocations and peaks at 2.1 MB. These figures were measured before engine #1266 changed the snapshot layout; the store issue (AIO-196) measures again on the pinned engine. At the proposed 60 s interval that is about 549 MB a day per instance, so the interval is set from a daily write budget, captures are staggered, and the store issue (AIO-196) sizes it before Ready. Owner decision: engine #1261 asks for a snapshot whose length follows the state, not the repeated block names.
- **Content ids and digests.** Confirming a mapping family in the library (procedure merged as library #297; 41 of its 137 rules have an eligible binding plan at library `37b6f1f4`, up from 22 at `15707e3`) changes bundle digests, not content ids. Neither is the key: deployments key on the program key, the SHA-256 of the CXF source, as above.
- **No stored previous time (engine development, 19 December).** No engine block stores a previous time any more. No output and no content id moves, but the snapshot layout changes, so the advance to the library release that carries engine 0.13.0 (AIO-283) refuses every older snapshot by version and each instance starts fresh, as the update row above already says. Nothing else in this note changes (AIO-196).

### Amendment on device flags

Made on 2026-12-19 by decision of the design lead (AIO-7, AIO-69): the input gate reads the device’s fault flag and holds the input by default; out of service passes with a mark; overridden and in alarm pass and are recorded. A binding may pass the fault flag for one input, with a reason and an approver, or hold on out of service. Live, replay, requalification and the shadow report change together, because they use one gate.

### Amendments on lost time and snapshot tiers

Made on 2026-12-19 in the text above, from the accepted notes on units, locale and time and on the performance budget (AIO-393), and from the engine lead’s reply of the same day. Owner decisions are marked where they stand.

- **A hypervisor pause** is found by the wall clock and is lost time. The note said before that a paused virtual machine is seen as a gap; that holds only when the operating system itself suspends (AIO-361, AIO-405, AIO-406).
- **The frame clock.** Frames are stamped from the boot clock, with its offset to UTC fixed once per process, so a settable clock never reaches a frame’s time. Reading the time again after a loss is not enough: the engine lead’s simulation showed that a continuous frame can still be reported after a lost one. Every restart and every loss starts a new frame tracker (AIO-195).
- **Two snapshot tiers and compression** replace one tier on the timer, and measured sizes replace the assumed 4 KB. That guess was far below the size of a snapshot as captured, and happens to be near the mean of a compressed one. The 381,071 B controller in the section above is a cooling-only terminal unit. Engine #1261 and #1262 are planned for engine 0.14.0 without a date, and nothing here waits for them (AIO-196).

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
