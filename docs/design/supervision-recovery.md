# Kelva design note: supervision, restart and recovery of the node's parts (AIO-537)

Design note for AIO-537, written on 2026-12-20 from the design pass of that day. Status: proposed. Owner questions 1
to 5 are decided. Design only: nothing here is built or measured. Facts about the node as built were read in kelva `development`
at `53858fb` (v0.1).

## Summary and recommendation

A stalled or overloaded service must never take the core of the node down, and people must be able to see, restart
and park the node's parts (owner, 2026-12-20). In v0.1 the opposite holds: any part that ends unasked stops the whole
node in order, and a planned stop releases every claim on the equipment, a person's override included
(`crates/kelva-node/src/node.rs`, "A part that ends by itself"; `node/claims.rs`). An API defect would therefore drop
every override in the building and then restart the node.

The node stays one process and one binary (owner decision). Inside it:

1. **Three failure classes.** The *core* fails as one and restarts the process. *Services* restart in place and, when
   they keep failing, are parked while the core runs on. *Jobs* are cancelled at a deadline and never restarted.
2. **Leases make a service restart safe.** A service that commands does it through leased claims, so a dead service's
   claims end by themselves and the field controller takes over. No service may hold a claim without an end.
3. **One supervisor** in `kelva-node` owns every running part, with a child specification per part: class, restart
   rule, restart limit, back-off, stall limit, stop limit and group. Children prove progress with a heartbeat.
4. **Bulkheads.** The core and the services run on two separate Tokio runtimes, so a flood or a blocking defect in a
   service cannot delay a lease timer, a field reply or a release.
5. **A watchdog chain that only the core can trip:** the board's hardware watchdog, the systemd service watchdog, and
   the supervisor, which feeds systemd only while every core child shows progress.
6. **A restart loop ends in a restricted start, never in a dead node** (owner, 2026-12-20, question 2).
7. **Parts are health points, node alarms and API operations,** also reachable over the console socket when the HTTP
   API is wedged.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| One Rust binary; drivers are Tokio tasks, the engine runs on scan threads (platform outline, AIO-7) | The supervisor works inside one process. Separate processes are kept for the parsers of question 4 only |
| On failure the node lets go; the field controller's own logic is the fail-safe (AIO-7, AIO-15) | Every recovery step ends in "claims lapse", never in a value the node chooses |
| The bar to stop is low and the bar to restart is high; a reboot never re-enables writes (AIO-15) | The restricted start trips Stop all automation and a person clears it |
| Administrator operations are people only and never offered to an agent (AIO-18) | Part control is an administer operation |
| Every queue is bounded and drops with a count (data patterns note, pattern 11); a start knows nothing (pattern 13) | A restarted service starts like any service start |
| Standby pair after the first release; a cold spare until then (AIO-177) | Unchanged. This note adds what the field can see |
| Decided 2026-12-20 (owner, question 1): a self-restart after a core fault keeps the claims | See "Restarting the process" |
| Decided 2026-12-20 (owner, question 2): a restart loop ends in a restricted start, and the node is never left down | See "Restarting the process" |
| Decided 2026-12-20 (owner, question 3): agents read part state and recommend; people act | See "Managing and watching the parts" |
| Decided 2026-12-20 (owner, question 4): parsers of imported and uploaded files run in a child process from v0.3 | See "Untrusted heavy work" |
| Decided 2026-12-20 (owner, question 5): the node publishes a heartbeat object on its BACnet device from v0.4 | See "Failover and the field" |
| Owner, 2026-12-20: sensible defaults with room to change them | Every figure here is a setting ("Settings") |

## Failure classes

| Class | Members | On a panic, a stall or an unasked end | When it keeps failing |
| --- | --- | --- | --- |
| Core | Clock port, node store, command authority (ledger, releases, stop switches, lease timers), the driver write half, collection into the latest-value table, the scan threads, the supervisor, the console socket | The process restarts and keeps its claims | Restricted start |
| Restartable core child | One driver network; one engine instance | As already defined: a network reconnects with a doubling wait (AIO-190); an instance rebuilds once, then parks (AIO-195) | Network: down, points down, alarm. Instance: parked |
| Service | Alarms, history, schedules, the fault service and its recorder, journal readers and the event stream, the outbox and notifications, the model graph, energy and demand, the HTTP API and the workspace, the Haystack view | Restarted in place after a back-off | Parked with a High node alarm; the core runs on until a person unparks it |
| Job | One API request, an export, a survey, a capture, a bundle, a graph query | Cancelled at its deadline; the caller gets a typed error | Never restarted by the node |

A part is core when its loss leaves the node unable to tell the truth about the equipment or to let go of it.
Alarms are a service: losing them blinds people but touches no equipment, and they already restart from stored state
with every live condition unknown (AIO-10). While alarms is down or parked, the supervisor reports it through the log,
the console screen and a health point the core serves through the API; the workspace shows a banner. It does not post
an alarm through the service that is down.

**The lease rule.** Schedules, demand response and the request service command through leased claims in command
authority. When such a service dies, its claims end at their lease and the point follows its behaviour on loss. So:
no service holds a claim without an end, and only a person's claim outlives a restart of the node unaided.

## The supervisor

One supervisor in `kelva-node` owns every child. It replaces v0.1's rule that nothing is started again in place, for
services; the core keeps that rule. A child is declared once, when the node is wired:

| Field | Meaning | Default for a service |
| --- | --- | --- |
| Class | Core, service or job | |
| Restart rule | Always, only after an unasked end, or never | Always |
| Restart limit | Restarts inside a window before the child is parked | 3 in 10 minutes |
| Back-off | The wait before each restart, doubling, reset once a window passes without a restart | 1 s, up to 60 s |
| Stall limit | The longest silence of its heartbeat before it counts as stalled | 30 s, or three of its own periods if that is shorter |
| Stop limit | How long a stop may take before the child is cut off | 5 s |
| Group | Children that restart with it because they read its output | None |
| Tables | The store tables it writes | From its crate |

- **Heartbeats.** Each child holds a handle and marks progress when it finishes a unit of work or when its idle wait
  comes round; a writer thread marks after each commit. The supervisor looks once a second on the boot clock. A child
  whose task is alive but whose heartbeat is silent is stalled: this catches a deadlock, a blocking call on a worker and
  a loop that never yields.
- **Stopping a stalled child.** A task is cancelled, then aborted at its stop limit. A thread cannot be killed: the
  supervisor abandons it, starts a new one with a fresh store connection and counts the abandoned thread. A second
  abandoned thread of the same child parks it. A stalled core thread is never abandoned; the process restarts.
- **The store's write lock.** SQLite has one write lock for the whole node store, so a service stuck inside a write
  transaction would stall the claim ledger. The store layer times each crate's write transactions. A service connection
  that holds the lock for more than 2 s is interrupted, its transaction rolls back with a typed error, and the
  supervisor counts a fault of that service. The data patterns note's 50 ms per transaction stays the target; 2 s is a
  guard. Core crates are not interrupted: a core transaction past the guard is a core stall.
- **Panics.** Release builds unwind, and a gate check refuses `panic = "abort"` in any profile: with abort, every
  contained fault would become a restart of the node. A service panic is caught at its child boundary. Shared state is
  changed only in steps that cannot panic halfway, and a lock is never held across an await.
- **A restart is a start.** A restarted service loads its stored state, treats every live condition as unknown,
  journals that it started and raises no authority (pattern 13). Every change of a child's state is journaled with its
  cause.

## Bulkheads

| Runs on | What | Why apart |
| --- | --- | --- |
| Core runtime: Tokio, 2 workers | Drivers, collection, command authority, the supervisor, the console socket, the watchdog ping | Nothing a person or a service does can delay a lease timer, a field reply or a release |
| Service runtime: Tokio, the remaining cores, at least 2 | The API, the event stream, alarms, schedules, the outbox, history intake, energy, graph queries | A flood or a blocking defect stays here |
| Scan threads, loader, state writer | Engine instances (AIO-7) | Unchanged |
| One writer thread per crate | Store writes | Unchanged, now with heartbeats |
| The service runtime's blocking pool, capped | Store reads for the API, file work | It cannot take every thread |

The runtimes meet only through bounded channels and the one-way handles that already exist. A service never awaits a
core future: it sends and waits on its own side with a deadline. The stop switches and a person's release have a
reserved lane: their own admission queue on the service runtime, and the same actions on the console socket, which runs
on the core runtime.

## The watchdog chain

1. **The board's hardware watchdog,** driven by systemd (`RuntimeWatchdogSec`, 30 s proposed), on the reference image
   and recommended in the install guide. It catches a hung kernel or a hung service manager.
2. **The systemd service watchdog,** `WatchdogSec=15s`. The node pings at least every 2 s. A miss means the supervisor
   itself is stuck, and systemd aborts the process.
3. **The supervisor** pings only while every core child has shown progress inside its stall limit: each scan thread,
   command authority's lease tick, collection, the core crates' writers, and a heartbeat task on each runtime that
   measures how late it is scheduled. A core stall found here ends the process within about 5 s, with a crash record
   that names the silent child.
4. **A service stall never stops the ping.** It restarts or parks the service.

An orderly stop with many claims takes up to about four minutes, which is longer than a usual stop timeout. The node
sends `EXTEND_TIMEOUT_USEC` while releases make progress, and the unit's `TimeoutStopSec` is set above the stop budget.

## Restarting the process

A core fault ends the process with an exit code of its own and a crash record in the node store: which child, why, and
the last progress of each core child. **The claims are kept** (owner, 2026-12-20, question 1): the process exits without
releasing, and the next start checks each claim as after a planned restart (command authority, "Leases across a
restart"), with the start-up grace for sequence claims. An orderly stop still releases, as today. A self-restart takes
seconds; releasing first would drop every override in the building and rewrite it on each core defect.

systemd restarts the node after `RestartSec=1s`, doubling to 60 s with `RestartSteps` and `RestartMaxDelaySec`
(systemd 254 and later). It never gives up: no start limit leaves the node down.

**The start log.** Beside the crash record in the store, every start and end is one line in
`/var/lib/kelva/lifecycle/starts.log`: append-only, one JSON object per line, the last 512 kept, with `time` (UTC,
RFC 3339), `boot` (kernel boot id), `build` (version), `event` (`start` or `end`), `clean` (on an end) and `cause`
(short text). The node writes the start line before it opens the store; the unit's `ExecStopPost=` writes the end line
from the exit status systemd passes, so a killed node still gets one. Restart counting reads this file and never opens
the store, so the update helper `kelva-updater` (its own unit, started by a path unit on `/var/lib/kelva/updates/request`; it owns the build switch, the health-window return and the restore swap, as the lifecycle note's amendment defines; owner, 2026-12-20) reads the same counts. An
unclean end inside a post-update health window belongs to that window: `kelva-updater` returns to the previous build and the end is not
counted below; the count runs on a committed build, starts afresh after a return, and a return that also fails the
window counts.

**Restricted start** (owner, 2026-12-20, question 2). At start the node reads the start log. After three unclean ends in
30 minutes it starts restricted: the core reads, alarms and history run, the API and the workspace serve, people's
claims are honoured, and Stop all automation is tripped by the node itself, recorded as such, with a High node alarm
that names the crashes. A person who has read the cause clears the stop in the usual way. One crash never leads to a
restricted start.

## Overload

Work is protected in this order and shed from the bottom:

1. Releases, the stop switches, lease renewals and expiries.
2. Field reads of bound points, and frames of active sequences.
3. Alarm evaluation and the journal.
4. Fault rules and history writes; history writes down its gaps.
5. API reads and streams, notifications, reports, diagnostics, graph builds, agents.

Each signal is a health point: how late each runtime's heartbeat runs, worker busy share and global queue depth from
Tokio's stable runtime metrics, scan load, queue depths and drop counts, writer lag, and memory against the unit's
`MemoryHigh`. When the service runtime runs late past a limit, the API answers new calls of the last group with `503`
and `Retry-After`, slow stream readers are cut off as the API note already says, and the reserved lane still passes.
`MemoryHigh` throttles and raises a node alarm, and the node drops what it can rebuild (graph query cache, history read
cache). `MemoryMax` with `OOMPolicy=kill` ends the whole unit, which then restarts like any core fault. The scan
threads keep their own shedding order (AIO-7).

## Managing and watching the parts

A child is in one state: starting, running, backing off, stalled, stopping, parked, or stopped by a person.

| Surface | What it gives |
| --- | --- |
| Health points per part (AIO-266) | State, restarts in 24 h, last cause, age of the last heartbeat, queue depth and drops, abandoned threads |
| Node alarms | A service parked (High); a service restarted more often in a day than its limit allows (Medium); a restricted start (High); a process restart (exists); the store lock guard tripped (Medium) |
| API operations | `parts.list` and `parts.get`; `parts.restart`, `parts.park` and `parts.unpark` for a service; `node.restart`, a planned restart that keeps claims; `node.diagnose`, every part's state and counts for the support bundle |
| The `kelva` tool and the console screen | The same over the console socket, so a node whose HTTP API is wedged can still be read and steered at the box or over SSH |
| The workspace | A node page with a row per part, its state and the actions the person may take; a banner while a service is parked |

Reading part state is a read right. Restarting or parking a service needs node administration; `node.restart` needs
node administration with a fresh sign-in. A core part has no restart of its own, by design: the way to restart command
authority is to restart the node. **Agents** read part state and may recommend an action; they cannot act on a part
(owner, 2026-12-20, question 3), because part control is an administer operation.

## Failover and what the field sees

The standby pair stays after the first release, for the fencing reason in the lifecycle note. The failover of a Kelva
site is the field controller: when the node goes, its leases lapse and each controller runs its own logic.

- **A node heartbeat object** on the node's minimal BACnet device (AIO-191; built under AIO-547, v0.4), a value the node changes every few
  seconds, lets a controller program or a BMS see within seconds that the node is gone, without waiting on a lease
  (question 5, decided 2026-12-20: yes).
- The bench measures the time from a core fault to the first accepted frame after the restart, beside the cold-spare
  restore time the lifecycle note asks for.

## Untrusted heavy work

Parsing an imported BMS export and decoding an uploaded floor plan meet hostile input that a bound in code does not
always catch. They run in a short-lived child process of the same binary, with a memory and time limit and no network,
from v0.3 (owner, 2026-12-20, question 4). Nothing else leaves the process.

## Settings

Every figure in this note is a default, not a constant (owner, 2026-12-20: sensible defaults, and room for integrators
and administrators to work off them). Each is a node setting, changed by a person with node administration, journaled,
and shown on the node page beside its default. A setting has a floor or a ceiling where going past it would let a
fault reach the equipment or hide one; a value outside it is refused with the reason, never clamped. Which role may
change which setting, and how settings map to Cedar actions, belongs to the settings and roles design pass.

| Setting | Default | Bounds | Per part |
| --- | --- | --- | --- |
| Restart limit of a service | 3 in 10 minutes | 1 to 20, in 1 to 120 minutes | Yes |
| Back-off of a service | 1 s doubling to 60 s | First 0.1 to 30 s; ceiling 1 to 900 s | Yes |
| Restart rule of a service | Always | Always, only after an unasked end, or never (a part restarted only by a person) | Yes |
| Stall limit of a service | 30 s, or three of its periods | 5 to 600 s | Yes |
| Stop limit of a service | 5 s | 1 to 60 s | Yes |
| Stall limit of a core child | Its own figure in the supervisor | Narrower only; never wider than the systemd watchdog allows | Yes |
| Store lock guard for a service | 2 s | 0.5 to 4 s, always under the store's 5 s busy timeout | Yes |
| Restricted start | 3 unclean ends in 30 minutes | 2 to 10 ends, in 10 to 240 minutes; cannot be turned off | No |
| What a restricted start stops | Stop all automation | Stop all automation, or Stop agents only | No |
| systemd `WatchdogSec`, ping interval | 15 s, 2 s | 5 to 60 s; ping at most a third of it | No |
| systemd restart delay | 1 s doubling to 60 s | First 1 to 30 s; ceiling 10 to 600 s; never a limit that leaves the node down | No |
| Hardware watchdog (`RuntimeWatchdogSec`) | 30 s on the reference image | Off, or 10 to 300 s | No |
| Runtime sizes | Core 2 workers; services the rest, at least 2 | Core 1 to 4; services at least 2 | No |
| Overload limit for the API | Service runtime late by 250 ms | 50 ms to 5 s; the reserved lane cannot be turned off | No |
| `MemoryHigh`, `MemoryMax` | From the hardware class (performance budget) | `MemoryHigh` below `MemoryMax` | No |
| Parser child limits | 512 MB, 60 s, no network | Memory 64 MB to 4 GB, time 5 to 600 s; network never | Per parser |

A part parked by a person stays parked across a restart of the node; a part parked by the supervisor gets a fresh
start, because the restart is its new chance.

## Proving it

A fault-injection kit in test builds makes any child panic, stall, block a worker, hold the store lock or grow its
memory. Each issue that adds a child ships its tests with it. The bench proves at each milestone that a stalled or
panicking service never stops a lease renewal, a release or a frame; that a core stall restarts the process in the
stated time with claims kept; and that a restart loop ends in a restricted start.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | When the node restarts itself after a core fault, what happens to the claims? | Keep them for the start-up check | Decided 2026-12-20: keep |
| 2 | What happens when the node keeps crashing? | Restricted start after 3 unclean ends in 30 minutes | Decided 2026-12-20: restricted start |
| 3 | May an agent restart or park a service? | No: read and recommend | Decided 2026-12-20: read and recommend only |
| 4 | Do parsers of untrusted files run in a child process? | Yes, imports and uploads, from v0.3 | Decided 2026-12-20: yes |
| 5 | Does the node publish a heartbeat object on BACnet? | Yes, in v0.4 | Decided 2026-12-20: yes, in v0.4 |

## Options rejected

| Option | Why not |
| --- | --- |
| Keep v0.1's rule: any part that ends stops the node | Every service defect becomes a restart of the node and, through the orderly stop, a release of every claim |
| OTP's default escalation, where a child out of restarts takes its parent down | For a supervisory node the climb costs every subscription and a frame of evidence on every fault rule; a parked service is an alarm instead |
| Each service in its own process | Against the one-binary decision, and every value would cross a process boundary; kept for untrusted parsers only |
| One shared Tokio runtime with priorities | Tokio has no task priorities; a blocking defect starves every task on its worker |
| Let systemd give up after its start limit | A node that stays down blinds the operator while the field runs alone |

## What this asks of other repositories

Nothing. The engine, the library and the protocol stacks are unchanged.

## Sources, and what was not checked

- [OTP design principles: supervisor behaviour](https://erlang.org/doc/system/sup_princ): restart strategies, intensity
  and period (default 1 in 5 s), child restart types, shutdown limits.
- [systemd.service, systemd 258](https://www.freedesktop.org/software/systemd/man/258/systemd.service.html) and
  [sd_watchdog_enabled(3)](https://man7.org/linux/man-pages/man3/sd_watchdog_enabled.3.html): `WatchdogSec`, the abort on
  a missed ping, `RestartSteps` and `RestartMaxDelaySec` (254), `EXTEND_TIMEOUT_USEC`, `OOMPolicy`.
- [Tokio `RuntimeMetrics`](https://docs.rs/tokio/latest/tokio/runtime/struct.RuntimeMetrics.html): worker count, alive
  tasks, global queue depth and worker busy time without an unstable build flag.
- Candea, Kawamoto and others, "Microreboot: a technique for cheap recovery", OSDI 2004
  ([doi:10.48550/arxiv.cs/0406005](https://doi.org/10.48550/arxiv.cs/0406005)); Candea, Cutler and Fox, "Improving
  availability with recursive microreboots" ([doi:10.1016/j.peva.2003.07.007](https://doi.org/10.1016/j.peva.2003.07.007)):
  restart the smallest part first, state kept apart from logic, lease-based resources.
- Bindschaedler, "Rebooting microreboot", 2026 preprint, not peer reviewed
  ([doi:10.48550/arxiv.2604.09963](https://doi.org/10.48550/arxiv.2604.09963)): restart storms in coupled services, and
  untrusted remediation agents.
- Zhu, "A review of fault tolerance and fault handling technologies for high-reliability industrial embedded systems",
  2026 ([doi:10.54254/2755-2721/2026.ld38773](https://doi.org/10.54254/2755-2721/2026.ld38773)): graded recovery.
- Asch, Jellum, Lohstroh and Lee, "Software-defined watchdog timers for cyber-physical systems", 2024
  ([doi:10.1109/les.2024.3467332](https://doi.org/10.1109/les.2024.3467332)).
- One PLC vendor's programming guide, "System and Task Watchdogs": a task watchdog with a sensitivity count, and system
  watchdogs that halt the controller or reboot it with no application running.

Not checked: the systemd version on the reference image (AIO-21); the time from a core fault to the first accepted
frame; the cost of two runtimes on a four-core board; that an interrupted transaction under `BEGIN IMMEDIATE` rolls
back cleanly through rusqlite (to prove in the store guard issue); how a BMS on the bench reads a heartbeat object.
