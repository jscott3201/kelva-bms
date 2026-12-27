# Kelva design note: supervision, restart and recovery of the node's parts (AIO-537)

Design note for AIO-537, written on 2026-12-20 from the design pass of that day. Status: proposed. Owner questions 1
to 5 are decided. Design only: nothing here is built or measured. Facts about the node as built were read in kelva `development`
at `53858fb` (v0.1).

## Summary and recommendation

A stalled or overloaded service must never take the core of the node down, and people must be able to see, restart
and park the node's parts (owner, 2026-12-20). A frozen service never stops automation (owner, 2026-12-22). In v0.1 the opposite holds: any part that ends unasked stops the whole
node in order, and a planned stop releases every claim on the equipment, a person's override included
(`crates/kelva-node/src/node.rs`, "A part that ends by itself"; `node/claims.rs`). An API defect would therefore drop
every override in the building and then restart the node.

The node stays one process and one binary (owner decision). Inside it:

1. **Three failure classes.** The *core* fails as one and restarts the process. *Services* restart in place and, when
   they keep failing, are parked while the core runs on, but for the API and the log writer, which are never parked. When the
   whole service runtime freezes the process goes on, and from v0.4 the runtime is replaced. *Jobs* are cancelled at a deadline and never restarted.
2. **Leases make a service restart safe.** A service that commands does it through leased claims, so a dead service's
   claims end by themselves and the field controller takes over. No service may hold a claim without an end.
3. **One supervisor** in `kelva-node` owns every running part, with a child specification per part: class, restart
   rule, restart limit, back-off, stall limit, stop limit and group. Children prove progress with a heartbeat.
4. **Bulkheads.** The core and the services run on two separate Tokio runtimes, so a flood or a blocking defect in a
   service cannot delay a lease timer, a field reply or a release.
5. **A watchdog chain that only the core can trip:** the board's hardware watchdog, the systemd service watchdog, and
   the supervisor, which feeds systemd only while every core child shows progress.
6. **A restart loop ends in a restricted start, never in a dead node** (owner, 2026-12-20, question 2), but for ends that
   a frozen service caused (owner, 2026-12-22).
7. **Parts are health points, node alarms and API operations,** also reachable over the console socket when the HTTP
   API is wedged.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| One Rust binary; drivers are Tokio tasks, the engine runs on scan threads (platform outline, AIO-7) | The supervisor works inside one process. Separate processes are kept for the parsers of question 4 and, once a loader exists, for driver plugins (owner, 2026-12-23) |
| On failure the node lets go; the field controller's own logic is the fail-safe (AIO-7, AIO-15) | Every recovery step ends in "claims lapse", never in a value the node chooses |
| The bar to stop is low and the bar to restart is high; a reboot never re-enables writes (AIO-15) | The restricted start trips Stop all automation and a person clears it |
| Administrator operations are people only and never offered to an agent (AIO-18) | Part control is an administer operation |
| Every queue is bounded and drops with a count (data patterns note, pattern 11); a start knows nothing (pattern 13) | A restarted service starts like any service start |
| Standby pair after the first release; a cold spare until then (AIO-177) | Unchanged. This note adds what the field can see |
| Decided 2026-12-20 (owner, question 1): a self-restart after a core fault keeps the claims | See "Restarting the process" |
| Decided 2026-12-20 (owner, question 2): a restart loop ends in a restricted start, and the node is never left down | See "Restarting the process" |
| Decided 2026-12-22 (owner, AIO-756): a frozen service never stops automation. Freezes of the service runtime, and the restarts they cause, do not count toward the restricted start | See “The supervisor” and “Restarting the process” |
| Decided 2026-12-26 (owner, AIO-1273): from v0.6 the node starts and runs the building even when its API cannot open, and goes on trying the API | See “The API is never parked” in “The supervisor” |
| Decided 2026-12-26 (design lead, AIO-1274): from v0.6 only one node of a box reaches real equipment | See “One node for a box” in “Restarting the process” |
| Decided 2026-12-20 (owner, question 3): agents read part state and recommend; people act | See "Managing and watching the parts" |
| Decided 2026-12-20 (owner, question 4): parsers of imported and uploaded files run in a child process from v0.4 Serve | See "Untrusted heavy work" |
| Decided 2026-12-20 (owner, question 5): the node publishes a heartbeat object on its BACnet device from v0.6 Command | See "Failover and the field" |
| Owner, 2026-12-20: sensible defaults with room to change them | Every figure here is a box setting, except the stall limits of the core parts, and until AIO-553 the stop limits of all parts and the store lock guard ("Settings") |

## Failure classes

| Class | Members | On a panic, a stall or an unasked end | When it keeps failing |
| --- | --- | --- | --- |
| Core | Clock port, node store, command authority (ledger, releases, stop switches, lease timers), the driver write half, collection into the latest-value table, the scan threads (not the loader or the state writer, which are services), the supervisor, the console socket | The process restarts and keeps its claims | Restricted start |
| Restartable core child | One driver network, with every task and listener it owns (the SNMP notification listener among them); one engine instance | As already defined: a network reconnects with a doubling wait (AIO-190); an instance rebuilds after a panic, and a second one within an hour parks it (AIO-663) | Network: down, points down, alarm. Instance: parked |
| Service | The HTTP API and the workspace, which are never parked (“The API is never parked” below); the log writer, with its own field values: restart rule always, restart limit none (it is never parked by the supervisor), back-off 1 s doubling to a cap of 60 s, and no person may park or stop it (`parts.park` and `parts.stop` refuse it with `part_not_stoppable`; `parts.restart` is allowed), since only stopping the node stops it; after three abandoned writer threads that hang at one time it is wedged: no new thread is started, records go to the system journal only, a High node alarm is raised, and only `parts.restart` or a node restart tries again; while it is down records go to the system journal, counted ([logging.md](logging.md)); alarms, history, schedules, the request service, the fault service and its recorder, journal readers and the event stream, the outbox and notifications, the model graph, energy and demand, the Haystack view, the runtime's loader and state writer | Restarted in place after a back-off | Parked with a High node alarm; the core runs on until a person unparks it. The API goes on trying. The whole runtime frozen: given up and built anew, from v0.4 |
| Job | One API request, an export, a survey, a capture, a bundle, a graph query, one parse of an untrusted file in the parser child | Cancelled at its deadline; the caller gets a typed error | Never restarted by the node, but for a fetch from the archive target, which goes on from its last part ([histories.md](histories.md)) |
| Plugin runner (only if a loader ships, no date) | One process per network that uses a driver plugin | Its network goes down and starts again with the driver's back-off; never a core fault, never an unclean end of the node | Its network is parked with a High node alarm until a person with the Administer node right unparks it, or the node restarts |

A panic of the node's own task, the one that starts the parts and runs the stop, is a core fault too: the process ends with
exit code 3 and keeps its claims (AIO-758).
A rule that hangs inside a frame hangs a scan thread, so it ends the process at every start until somebody
names another rule in the node file, which always has one. In v0.2 no change of the file helps, because the node takes only
one rule of the library, AHU-0039; a person reports it and takes a build that has the defect fixed.
Nothing catches that before the restricted start (AIO-541, v0.6). That is accepted, because until v0.5.1 the only rules are
those of the node file; the guide says what to do (design lead, 2026-12-23, AIO-539).

A part is core when its loss leaves the node unable to tell the truth about the equipment or to let go of it.
The loader and the state writer fail that test: running instances keep their frames without them, and slow flash
under the state writer must not restart the node. A stalled state writer is restarted like any service, and the
snapshots it missed are written on its next pass.
Alarms are a service: losing them blinds people but touches no equipment, and they already restart from stored state
with every live condition unknown (AIO-10). While alarms is down or parked, the supervisor reports it through the log,
the console screen and a health point the core serves through the API; the workspace shows a banner. It does not post
an alarm through the service that is down.

**The lease rule.** Schedules and demand response command through leased claims in command authority. When demand
response dies, its claims end at their lease and the point follows its behaviour on loss. A schedule holds its values
longer: command authority keeps its claims for the schedule's own limit, 60 minutes by default, and then lets them go
(owner, 2026-12-19; [schedules-calendars.md](schedules-calendars.md), “Failure”). The schedule evaluator has a thread of
its own, like the recorder, so a freeze of the API does not reach it (design lead, 2026-12-23, AIO-756). The request service's claims
are not renewed: each has the end of the latest request behind it as its deadline, and the core releases it then
whether or not the service runs ([after-hours-requests.md](after-hours-requests.md)). So: no service holds a claim
without an end, and only a person's claim and an occupant request's outlive a restart of the node unaided.

## The supervisor

One supervisor in `kelva-node` owns every child. It replaces v0.1's rule that nothing is started again in place, for
services; the core keeps that rule. A child is declared once, when the node is wired:

| Field | Meaning | Default for a service |
| --- | --- | --- |
| Class | Core, service or job | |
| Restart rule | Always, or by a person. A core part has neither: it is never started again in place | Always |
| Restart limit | Restarts inside a window before the child is parked, but for one after a silence at the store, or none for a child that is never parked (the API and the log writer) | 3 in 10 minutes; a second trip of the store guard by its own doing inside this window parks at once, but for these two |
| Back-off | The wait before each restart, doubling, reset once a window passes without a restart | 1 s, up to 60 s |
| Stall limit | The longest silence of its heartbeat before it counts as stalled | 30 s. For a core part 10 s, a constant |
| Stop limit | How long a stop may take before the child is cut off | Each part has its own (“Settings”) |
| Group | Children that restart with it because they read its output | None |
| Tables | The store tables it writes | From its crate |

- **Heartbeats.** Each child holds a handle and marks progress when it finishes a unit of work or when its idle wait
  comes round, at least every 2 s, so a scan thread needs no figure of its own whatever its periods are; the writer
  thread of a service marks after each commit. The driver's wait before it opens a link again is such a wait. So is the wait for a
  device's answer, but only for as long as that call's own time limit: a call that outlives its limit marks no more.
  So is the wait for a second look at a damaged place in the journal, for 30 s at most, and it ends at once when the
  part is to stop.
  One try at the store, with its wait of up to 5 s for the turn and the lock together, is one unit of work. A child that is stopping is judged by its
  stop limit. The node store has a specification and states and no heartbeat. All that it runs of its own is
  its checkpoint thread, and one that hangs holds up nobody, but for the one with a turn from v0.3 on (data patterns note, AIO-1041, AIO-1095). A
  service's writer that hangs on it is the one that goes silent (AIO-744). A core writer has no heartbeat of its own. The supervisor looks once a second on the boot clock. A child
  whose task is alive but whose heartbeat is silent is stalled: this catches a deadlock, a blocking call on a worker and
  a loop that never yields. The supervisor subtracts its own lateness from each silence: when its tick runs late (a
  suspended virtual machine, a host under swap), it does not read every child as stalled, and a late tick of its own is
  reported as such.
- **Stopping a stalled child.** A task is cancelled, then aborted at its stop limit. An abort acts only at an await,
  so a task that never yields keeps its worker. The API and the log writer, which are never parked, are replaced all the
  same. On a runtime that goes on, another service is not started again before its old task has ended, and is parked when that
  takes longer than the window of its restart limit; the first service besides the API that runs as a task builds this, since
  the loader and the recorder are threads. A thread cannot be killed either: the supervisor abandons it and has a new one started
  with a fresh store connection. A second one that hangs at the same time parks the service, but for these two, which
  may have three. After its third the log writer is wedged; the API goes on without a writer until one of them ends, and
  refuses only what has to be stored through it. A stalled core thread is never abandoned; the process restarts.
  For the API only the threads of a start that hang count toward its three. A task that keeps a worker does not, and
  stops no start: otherwise three such tasks would keep the API off although a worker is free. A question of an old API
  that hangs on the disk holds a thread as well. That stays bounded because each start reads from the store before the
  API serves anything, so while the disk hangs the next start waits and no further API begins (design lead,
  2026-12-23, AIO-1114).
- **What counts as lost.** A worker counts for as long as its task has not ended, and a thread for as long as it hangs:
  a call that blocks for 40 s and returns has lost nothing. Each is a health point. A request that keeps a worker past
  its deadline is told in the log with its operation. The API is not replaced for it, because that would not free the
  worker.
- **A repeated request that blocks** (AIO-543, v0.4). An operation whose request has kept its worker for 5 s without a
  pause is refused as `node_busy` until that worker is free. When a runtime is given up, the operations that hold its workers stay
  refused on the new one until those workers end. Never a release or a stop switch. The deadline of a request, 60 s, would
  come too late: a page that asks every 5 s could take every worker, on one runtime after the other. Until v0.4 the node
  listens on the box only.
- **The wake-up** (design lead, 2026-12-23, AIO-758). One blocked worker can stop every timer of a runtime, when it is
  the one that drives them. So the supervisor's thread sends an empty task into each runtime at every look. The timers
  then go on for as long as one worker is free (measured by the build lead with the pinned Tokio, on 2 and on 4 workers).
  There is one exception: Tokio keeps the task that was woken last in a slot of its worker, and no other worker takes it
  from there. So a task that wakes a core part and then blocks in the same poll holds that part, and the process ends with
  its claims kept. No code of the node does this, and with two runtimes (AIO-539) no service can.
  While the last wake-up of a runtime has not run, no service on it is judged, stopped or counted. While 30 wait in a
  runtime no further one is sent, so they do not pile up in one that is frozen.
- **A frozen service runtime** is given up and a new one is built (design lead, 2026-12-23, AIO-1165, for the owner's
  decision of 2026-12-22). It is frozen when no wake-up has run on it for 30 s: every worker of it is gone. The silence is
  counted in looks, one second each at most, and any wake-up that runs ends it, so being late is not being frozen. The
  admission limits keep a flood below that. The process, the claims, the sequences and the field reads go on, with a High
  node alarm.
- **What starts on the new runtime.** The services that ran on the old one start on the new one, as at a start, although
  their old tasks have not ended; the rule above is for one task on a runtime that goes on. That counts against no
  restart limit. One that a person parked or stopped, or that the supervisor parked, stays so. A service with a thread of
  its own, such as the recorder, the log writer or the schedule evaluator, is not touched. This is safe because what was
  given up can neither store (“Fencing an abandoned writer”) nor command (“Fencing a given-up commander”). What was
  admitted on the old one counts against no limit of the new one, and its connections are not served any more.
- **How often.** Three may hang at one time. After the third no new one is built until the threads of one have ended; from
  v0.6 the node restarts itself once in 24 hours for it (“Restarting the process”), because the browser, the alarms and
  demand response would otherwise stay down until a person comes. While the services are down, their claims end by the
  lease rule above. Once a stop is asked for, no runtime is built, and the node does not restart itself for one. A stop waits for the parts on a
  runtime and for its end only inside the limits it has anyway. At a start of the node, opening the API is a step like any other until v0.6: it has its
  limit, and a start whose API cannot open is refused. From v0.6 on such a start goes on without it (“The API is never parked” below). The core runtime is never replaced: its silence is a core fault. The replacement comes with v0.4
  (AIO-1165; owner, 2026-12-26). Until then a frozen service runtime is told at ERROR after 30 s and stays as it is: the
  core goes on, and the API is away until a person restarts the node.
- **The new runtime is built on a thread of its own,** one at a time, and the supervisor only decides on it (design lead,
  2026-12-26, AIO-1165). Tokio ends a build with a panic when the system gives it no thread for a worker, and the build can hang then,
  because dropping what is half built waits without a limit for the workers that already run (read in the source of 1.54.2, not
  tried). On the supervisor's thread that would end the ping, and a frozen service would restart the node after all.
  - A build that fails is no fault of the core. The next try has the back-off of the API, 60 s at most.
  - A build that has not come back after 30 s, counted in looks, counts as one that hangs. The next may then begin after the back-off,
    while fewer than three hang. If it comes back after all, its runtime is thrown away without waiting for it, and it counts until
    its threads have ended. Without a limit, one build that hangs would keep the API away until a person restarts the node.
  - Among the three counts every runtime that still has a thread: one that was given up, one whose build hangs, and what a failed build
    has left behind. Without that, a box that is short of threads would lose a few more at each try.
  - A runtime that is ready only after a stop was asked for is thrown away, and the stop does not wait for it.
- **The look that gives a runtime up closes the handles made for it,** and no other. It does so before a new one is built, and also when
  none may be built any more. So a write that hung in the old runtime is refused whenever it comes free, also after the third
  (design lead, 2026-12-26, AIO-1165).
- **A start of the API that is under way then** belongs to one runtime. It takes the runtime and the handle to command authority in
  one step, which the giving up cannot fall into, and only after it has read from the store: a start that hangs on the store
  holds no runtime, and gets no second start beside it. A start that has the old runtime is given up with it. Until the new one is ready there is no
  runtime to take: a start that comes to that step then ends, counts against no limit, and the next begins with the new runtime. One
  that takes the new runtime goes on, and its handle stays open (design lead, 2026-12-26, AIO-1165).
- **Connections on a runtime that was given up** stay open and silent until its threads end. The node does not close them. A client of
  the event stream misses the heartbeat, which comes every 15 s, and any other has its own time limit. The guide says to connect
  again (design lead, 2026-12-26, AIO-1165).
- **No frozen service holds up the core.** What the core and a service share is locked only inside the crate that owns
  it, for a copy in or out (from v0.6 only for a pointer or a number, “What a reader must not hold up” below), never across an await and never while code of a service runs. So what was given up holds no
  lock that the core or a new service needs. A lock that hangs all the same is a core fault.
- **The API is never parked** (design lead, 2026-12-23, AIO-1114). While it is down nobody can see a point, release an
  override or trip a stop switch over the network, and the console socket needs somebody at the box or on SSH. So it has
  no restart limit, and a setting cannot put its back-off above 60 s. A trip of the store guard by its
  own doing is a failure like any other for it, and never parks it (AIO-1043). Nobody can park or stop it
  (`part_not_stoppable`); `parts.restart` is allowed. When it fails more often than the restart limit of a service allows, a High node alarm says so. The node keeps the listening socket and gives each new
  API a handle to it, so no other program takes the port, and new connections wait in its queue during the back-off.
  Open connections and event streams end. When the API ended because its listener failed, the node closes the socket and
  binds again before the next start, but only when no API that was given up has a handle to it any more. While one has,
  the port cannot be bound again, and the next API gets a handle to the socket that is there. The node also keeps the
  count of the commands in a minute, so an API that keeps failing lets no more through than the setting says.
  - **From v0.6 this holds at a start of the node too** (owner, 2026-12-26, AIO-1273). A port that is taken, an address that the box does
    not have yet, or a first opening that fails or hangs refuses no start. The core starts, keeps the claims from before and
    runs what commands equipment, and the API is backing off from the beginning until it opens. A line at ERROR gives the
    cause. An address in the node file that is no address still refuses the start, like every other fault of the file.
    Until v0.6 the start is refused, because the node commands no real equipment before. The port of the API then no longer keeps a
    second node off the box. The lock of “One node for a box” (“Restarting the process”) does, and it is built first.
  - **The High node alarm waits for 60 s after the start** as long as the API has not opened since (design lead, 2026-12-26, AIO-1273). An
    address often arrives a few seconds after the box has booted, and the restart limit alone would raise it after about 7 s. Until then
    a try that fails counts for the back-off only. After the 60 s, or once the API has opened, the rule above holds.
  - **An API without a listener is no API that fails.** While no interface of the box has the management role, the node opens none on
    purpose ([node-lifecycle-security.md](node-lifecycle-security.md), “The host firewall of v0.5.2”). The log says so once, and there is no line at ERROR and no
    High alarm for it. The console socket serves as always.
  - **A restricted start without its API** stays restricted until the API opens. At the console a person can trip a stop switch and
    not reset one, so automation stays stopped. That is the safe side, and it is kept so.
- **When another service is down,** the API answers its routes with `503` and `part_down`, naming the part. The event
  stream and the Haystack view are such services. A release needs neither.
- **What waits outlives the thread.** The queue into a service part, and what it has taken from there and not stored,
  belong to the node and not to the thread: the orders of the loader (AIO-663) and the events of the fault recorder
  (AIO-1115). Their bound and the count of what did not fit stay as they are, also while the part is parked. A thread commits
  a copy and holds no lock on what waits. Once it is given up, it takes nothing more from the queue or the list. The
  replacement stores what waited first. An event keeps the session it was found in, and is stored only when
  the newest one of its rule and equipment is older, by session and then by `due_ns`. So it is stored once, also when
  the hung commit lands after all. The next session begins once the generation of the new writer is stored, with a number
  above every stored and every waiting one. What a panic had in hand is lost and counted. A reader sees the newest stored
  event meanwhile, and how many wait. What still waits when the node stops is counted in its last line.
- **The supervisor only decides on a restart.** Opening the connection and starting the thread is the work of a helper that
  it does not wait for, one at a time for each part. It opens a connection of its own to the store that is open already,
  and never opens the store anew. While its start hangs on the store, no second one is begun, the
  next try waits for it, and it counts neither as a failure nor as an abandoned thread. A start that
  hangs on anything but the store for its stall limit has failed, and its thread counts as one that hangs. A service that is backing off when
  the node stops is not started again.
- **Fencing an abandoned writer.** An abandoned writer thread that wakes later must not commit with its old
  connection, or a service's tables would have two writers. So the writer of a service carries a generation number,
  stored in the node store: one for each service part, under the part's name. The supervisor only decides on a
  replacement; a writer raises the generation itself when it is opened, as its first change, before it takes any work,
  also at an ordinary start, so a slow statement never delays the supervisor's loop or its ping decision. When the store
  does not take that first change, the start does not fail. The writer refuses its changes and reads until the number
  is stored, and tries again no sooner than 1 s later, doubling to 60 s, but for its last act at a stop. That does not count toward parking. The store's health condition stands meanwhile, as when a
  connection cannot be opened again. Every change
  checks its generation inside its transaction and is refused with a typed error when it is stale. A connection opened
  anew after an error keeps the number, and a writer that was given up raises nothing. The writers of core
  parts have none: a core part is never abandoned, and the core parts of a crate may have more than one writer. What
  counts is the class of the part and not its crate: the state writer is a service in the runtime, a core crate, and its
  writer is a service's (design lead, 2026-12-23, AIO-540).
- **Fencing a given-up commander** (design lead, 2026-12-23, AIO-1111). Each start of the API, or of a service that
  commands, gets a handle of its own to command authority. Command authority looks at it when it takes the order: a write
  or a renewal through a closed handle is refused and nothing is sent. A generation in the store does not cover this,
  because an abort acts only where a task waits: a request that hung for twenty minutes would send its write when it
  comes free (the build lead tried it: the order went out in 12 of 12 runs after an abort, and in 12 of 12 after the
  runtime was given up).
  - *When it closes.* The node closes it as soon as the part has ended, in whatever way, or is given up: before the
    back-off, before it is parked, and before the releases of a stop. At a restart that a person asked for, that is after
    the part's own stop, so that requests under way have their stop time.
  - *What passes.* Three things pass through a closed handle: a release, the trip of a stop switch, and from v0.4 an act
    that only takes authority away ([configuration-identity.md](configuration-identity.md), "Acts that only take authority
    away"; AIO-1091). Everything else is refused and nothing is sent, the reset of a stop switch included. A late release names its claim by id, so it never
    ends one that was placed anew. An extension today is a claim of its own with its own id, which somebody decided anew, so
    a late release does not end it either. It would end one whose renewal keeps the id ([command-authority.md](command-authority.md)).
  - *Taken* means that command authority begins to carry the order out, not that it waits in the line. What still waits
    when the handle closes is refused. An order that was taken before runs to its end.
  - *The key is free again.* The refusal has a rule of its own, as after a failure of the storage. So the same request
    with the same key through the new API is carried out.
  - *A publish of the site configuration.* The API hands it over as an order, and the core side looks at the handle when it
    takes it (AIO-1043). The check of the base revision alone is not enough: with no other publish in between, a change
    that everybody had given up would take effect hours later.
  - *Where it lives.* Whether a start of a part may still act is a small type in `kelva-base`, beside `Heartbeat`. The node
    makes one for each start and closes it. `Commands` holds it, and command authority reads it. The node has a handle of
    its own for its stop and for the reverse change of the confirm window. It is never closed.
  - The claims belong to the schedule or the caller and not to the handle, so the replacement goes on with them.
- **The store's write lock.** SQLite has one write lock for the whole node store, so a service stuck inside a write
  transaction, which is its turn in the store's queue, would stall the claim ledger. `Writer::change` in `kelva-base` runs a crate's Rust closure inside a
  `BEGIN IMMEDIATE` transaction; a closure that blocks or loops between statements holds the lock, and an interrupt
  stops only a running statement. So a service writes without running its own code inside the transaction: it builds
  a prepared change (the rows, the statements and the journal entries, bound and checked) before it asks, and its writer
  thread runs only that. The change can begin with a condition, one statement that has to change a row; when it changes
  none, nothing else is done and the answer is “already there”, so a second try after “not known” stores nothing twice.
  The type a service part gets admits no closure, so the rule is held by the API's shape, not by review. The
  closure form stays for the core parts.
- **The store guard** (design lead, 2026-12-23, AIO-540). A change of a service that has held the lock for more than 2 s
  before its commit has begun is interrupted and rolls back whole with a typed error.
  The time counts from when the change has the lock: neither the wait for the turn nor a writer outside the process is the
  service's doing. It is looked at before each statement and once more before the commit. Then the guard is taken off. A
  commit that has begun runs to its end, keeps its answer and is never a trip of the guard, because nobody can end it and
  a slow disk is no defect of the service. Only the stall limit of the service still judges it, like any call that does
  not come back. A run that is silent for that limit while it is at the store is given up and replaced, but the restart counts
  only for the back-off and not for the restart limit, so a disk that hangs, comes back and hangs again parks nothing.
  It does count in the restarts in 24 h and for the alarm of a service restarted too often in a day, because nothing else
  then tells a person of the disk. Silence anywhere else counts as before, and two threads that hang at one time still
  park it (design lead, 2026-12-24, AIO-1115). A service says itself that it is at the store: the recorder does, and the
  state writer from AIO-1114 on. The data patterns note's 50 ms per transaction stays the target; 2 s is a guard.
- **Whose doing a trip was** (design lead, 2026-12-23, AIO-1115). It is the service's own when its thread was computing for at
  least half of the time, by the thread's own clock, and then a fault of the service. When the computing time
  cannot be read, the trip is the disk's. Every other one is the disk's, or that of a busy box: a statement that reads a page can wait for the disk as a commit does.
  On a virtual machine whose kernel does not take off the time that a busy host kept, such time counts as computing, so a
  trip can look like the service's own. That is not measured; the simulated runs before v0.12 look at it. A change that
  tripped for the disk is refused like one
  that was refused as busy and tried again, no sooner than 1 s later, doubling to 60 s until one is stored, because each
  try holds the store for 2 s. It restarts nothing and parks nothing, and the store's health condition tells a person
  when a change of a service has waited for 10 minutes (AIO-1304). A service that reads far too much from the disk by its
  own mistake counts as the disk's. The guard cannot end long work inside one step of a statement: a `DELETE` without a
  condition and a `DROP TABLE` ran past it on a large table (measured by the build lead). So a service deletes in pieces and
  with a condition, and drops or empties no table.
- **A slow change of a core part** is not interrupted and is no stall by itself, because a slow disk would then restart
  the node again and again. Past 2 s it is said in the log while it still runs, with the crate, once until one is quick
  again, and it shows in the lock hold time of the crate; a slow commit of a service is told in the same way. No thread
  watches for it: a change that waits behind it and is refused as busy says who has held the store and for how long.
  When nobody waits, nobody is held up, and it is said when the change ends. That is so until AIO-1304: from then on the
  health condition reads from the queue since when the store is held. The line comes only when the store has been held
  for more than 2 s; a command that is refused earlier, after its 0.8 s, says nothing in the log. A core part is stalled when its heartbeat is
  silent for its stall limit, and by nothing else. The ledger's writes run apart from command authority, which waits one
  second for them and goes on marking, so a disk that hangs does not end the node that way (AIO-540).
- **A core write that has to wait.** Writers take turns in one queue inside the process, and the claim ledger's lane goes first ([data-and-service-patterns.md](data-and-service-patterns.md), "One writer per crate, short transactions"), so it waits for the change under way and not for a whole bulk job. A write that would raise authority (a new claim, a higher level)
  waits at most its own short limit, 800 ms for its turn and the lock together, and then fails with a typed busy error: the write is
  not sent, and the caller sees why. The ledger starts no pause for it, because the disk did not fail. A release never depends on the store: it goes to the device from memory and is
  recorded when its turn comes, as data patterns pattern 10 says. It does give the disk a moment first: 1 s at most for one
  call, and once the ends that are due have waited 1 s together, the store rests for 1 s. So an end that is alone waits just under 2 s at most
  on a slow disk. After the rest the store is asked again, and of many ends the last one waits longer: of 40 that were due together, at a
  device that took 0.3 s for each, the last went out after 12.8 s with a healthy disk and after 52.8 s with calls of 1.2 s (measured by the
  build lead's reviewer). An end that comes while a write is under way waits for the calls of that write as well, up to about 4 s. Calls of
  0.1 s or less do not count towards the second, so the last of many ends goes after the changes of all of them (corrected 2026-12-26, AIO-667).
  **From v0.6 many ends wait for a slow disk no longer than one** (design lead, 2026-12-26, AIO-1280). Ends that are due together have one second
  in all, which begins anew only when no end is due any more. **Every call counts towards it, the quick ones too.** After it their changes are still
  handed to the store, one call at a time, and no release waits for the answer. So the disk costs a group just under 2 s once, however large the
  group is, and the records follow as fast as the disk takes them. On a healthy disk, with calls of a few milliseconds, the ends of a small group are stored before
  their releases are sent. In a group of a hundred or more the later ones may be sent first, and their records follow within milliseconds. A crash in between leaves no value without a claim on the disk (tried by the build lead's reviewer in a model of two claims). What
  the next start does with a claim whose release was through is in command authority, "What a start does with each claim" (AIO-1284). A lease renewal never touches the store: it is an update in memory, with no
  database write and no device traffic (command authority, "Standing claims from sequences"), so a held lock cannot make a lease lapse. The residual path, stated plainly: a
  service statement that SQLite cannot interrupt in time, or a commit that a slow disk holds up, still keeps the lock
  from core writes, and a raising write is then refused as busy at its limit. So does a change of a service that holds
  the lock for more than 0.8 s and less than 2 s: it trips nothing, and the raising write behind it is refused all the
  same. The first trip of the guard that is the service's own restarts the service after its back-off. A second one inside the window of the restart limit parks it, but for the API,
  although the restart limit allows more, because each trip holds up the ledger.
- **Panics.** Release builds unwind, and a gate check refuses `panic = "abort"` in any profile: with abort, every
  contained fault would become a restart of the node. A service panic is caught at its child boundary. Shared state is
  changed only in steps that cannot panic halfway, and a lock is never held across an await.
- **A restart is a start.** A restarted service loads its stored state, treats every live condition as unknown,
  journals that it started and raises no authority (pattern 13).
- **What is written about a child.** Every change of a child's state is in the log with its cause. The journal has one
  kind for it, `node.part.changed`, by the service `node`, which is also its subject: the part's code, the state
  before and after, and the cause as a code, with no free text. The changes that belong to an ordinary start or stop
  of the whole node are in the log only, because the node's own start and stop entries say the same. An entry that the
  store cannot take is not kept, and nothing waits for it; the next one that is stored says
  how many before it were not (AIO-744). The part's state then counts as not told: a minute later one entry is tried
  with the state of that moment, and so on once a minute until one is stored. Otherwise the journal could say
  "running" for as long as the part hangs. The log says it for the first refusal, and once more when the journal has
  the state of that part again, with the number of refusals. The changes that a refused entry had held back go on to
  the next one, so what is stored counts each change of a part once, or twice when nobody knew whether the refused entry
  was stored (AIO-745, AIO-621).
- **A part that keeps changing** has at most one entry a minute, so that a part which falls silent and recovers for
  days does not fill a journal that is never pruned. A change inside that minute is held back. When the minute is
  over, one entry is written with the state that holds then and how many were held back; where that state is the one
  the newest entry has, it is written all the same, for the count. Four changes are never held back and take the
  count with them: ended unasked and a trip of the store guard by the part's own doing (both but for the parts of the
  next point), parked, and stopped by a person. What has no entry yet when the node stops gets one
  line in the log for each part, with the count, so that the stop does not wait for the store (design lead, 2026-12-22).
- **A part without a restart limit that keeps failing** could still make an entry a minute for ever, because nothing parks
  it. Its first three ends in an hour have their entries at once, like those of any part. From the fourth on it has one
  entry an hour, with the state that holds then and how many ends and other changes were held back, until an hour has
  passed without an end. At most one entry of such a part waits for the store, an end as well, and what comes meanwhile is
  counted with the next. The log has each end (design lead, 2026-12-23, AIO-1114).
  **A service that is replaced because it was silent at the store** keeps the same pace for these restarts, because they do
  not count toward its limit and so nothing parks it either: on a disk whose every commit hangs it was measured at about
  1,400 entries a day. An end that does count, a trip by its own doing, a park and a stop by a person still have their
  entry at once and take the count with them (design lead, 2026-12-24, AIO-1114).
  An end that nobody asked for and that counts has its entry at once also when another entry of the part still waits for
  the store. A hang or a failed start that counts has it at once only within an hour after the part was silent at the
  store; otherwise it waits for its minute, like any change. After an entry that the store refuses, the next has the
  state and the cause of then, with the count: the cause of the refused one is in the log only.
- **At most 8 entries of one part wait for the store,** a fixed number: a part with the default restart limit needs five.
  The entries of all parts, of the scan threads and of the clock share one queue of 64. A ninth of the same part is
  refused as by a full queue: a line in the log, counted, and tried again a minute later, once it is known what
  became of those that wait. So one part that goes on failing while the store says nothing keeps out no entry of the
  others. About eight services that do so together could still fill the queue, and then each is refused and tried again
  in the same way (design lead, 2026-12-24, AIO-1114).
- **An order of several calls.** Command authority marks for each call to a device and not for the whole order, so an
  order that hangs shows after one call's time limit and the stall limit (AIO-758).
- **The exit for a core fault is the supervisor's own act** (design lead, 2026-12-22, AIO-758). Its thread belongs to
  no runtime and takes no lock of a part, so it goes on when every task of the node hangs. It writes the line that
  names the part, gives the log 1 s for its last lines and ends the process with exit code 3. The crash record, once
  there is one (AIO-541), is written by another thread, and the exit waits for it only inside its 5 s. The one
  fault that it cannot see is its own end; the node's task sees that and ends the process the same way.
- **What a hung part must not hold up.** A part that hangs can hold the lock of its own state, and a limit on a task
  does not interrupt a wait for a lock. So the task that waits for a stop, and the one that runs it, read nothing from a
  part themselves: each such read, the health for the log among them, runs in a task or thread of its own that they can
  give up at a limit. The health for the log has a thread of its own, with one read at a time, because a read that
  hangs on a runtime would take one of its workers. The log takes the copy of the driver's health that the driver leaves outside
  its lock, and so does every service (AIO-539). **A stop reads the driver itself,** each time with a limit of 2 s: it ends the
  wait for the releases when no device can answer any more, and a copy from before a device came back would end
  it too early and leave a value on the equipment (design lead, 2026-12-26, AIO-539). No answer in that time is never taken for
  "no device can answer": the stop goes on releasing.
  What a stop could not read in time is "not known" in its last line and in its journal entry.
- **What a reader must not hold up** (design lead, 2026-12-26, AIO-1279, v0.6). A core part shares its state as a finished
  copy. Whoever reads takes the pointer to it, and the lock is held for as long as a pointer or a number takes to change
  hands. Nobody copies, allocates, frees, asks the disk or writes a line while holding a lock that a core part takes on the way of a
  release: the old copy is dropped after the lock. A claim leaves the list only once its end is on the disk, so whoever looks in the list first
  and on the disk after that finds it. **This holds for each lock on that way, the board and the line of the driver too,** and for everybody but the core parts:
  a service, the API, and the stop. A core part may change under such a lock what it owns or shares with another core part, on the threads of the core, and make the copy there, as the
  driver does. A release waits for those threads in any case. It asks no disk there, writes no line and awaits nothing. A stop still asks the driver
  itself, but only whether a device can answer and whether the driver has ended. The driver answers that without a copy. The time limit of the core for the disk does not cover a wait for a lock, so a reader that is held up for memory or
  for a processor would hold the release up with it. Until AIO-1279 the list of the open claims is still copied under its lock. A
  reader that hangs with it for good ends the process, which keeps its claims. The core's own threads still wait when the
  machine gives them no memory or no processor: this rule takes away only the wait for others.
- **A stop that was asked for goes before the exit.** From then on a silent part does not end the process: the stop
  goes on, gives up at its limit what hangs, and releases every claim that it still can. The supervisor counts the whole
  stop, from the look that sees the request, also when the node is still starting. At its limit, which is the
  limits of all steps, the last lines and 10 s more, about four minutes in all, it ends the process as for a core fault. During the start the stop first waits for
  the step under way, 20 s at most, and the limit counts from there.
- **The supervisor itself** is a core part without a watcher. Its end is a core fault like any other: the process ends and
  keeps its claims (AIO-758), and the stop entry, once a core fault writes one (AIO-541), has the cause of a core fault
  with the part `supervisor`. That code is in the stop entry only.

## Bulkheads

| Runs on | What | Why apart |
| --- | --- | --- |
| The supervisor's own thread | The look at the parts, the exit for a core fault, the watchdog ping | It goes on when every worker of both runtimes is stuck |
| Core runtime: Tokio, 2 workers | Drivers, collection, command authority, the console socket, the task that hears the signals, and the node's own task, which has the start and the stop with every release (design lead, 2026-12-24, AIO-539). That task is on the main thread, so the heartbeat of the runtime does not see it hang; a stop has the supervisor's limit for that. What the start does for the API alone runs on the service runtime | Nothing a person or a service does can delay a lease timer, a field reply or a release |
| Service runtime: Tokio, the remaining cores, at least 2 | The API, the event stream, alarms, the outbox, history intake, energy, graph queries | A flood or a blocking defect stays here |
| Scan threads, loader, state writer | Engine instances (AIO-7) | Unchanged |
| The schedule evaluator's own thread | What the schedules command | A frozen service runtime does not stop a schedule |
| The writer threads: one for each service part that writes, one or more for the core parts of a crate | Store writes | A service's writer has a heartbeat. A core part's has none: the store's health condition tells when it hangs (“The watchdog chain”) |
| The service runtime's blocking pool, 16 threads at most | Store reads for the API, file work | It cannot take every thread |

At the end of the process the two runtimes share 2 s: the services get up to 1 s first, and the core at least 1 s after them.

The runtimes meet only through bounded channels and the one-way handles that already exist. A service never awaits a
core future: it sends and waits on its own side with a deadline. Every release, by a person,
an agent or a service, and the stop switches have a reserved lane: lowering authority is never held back by a budget,
so their own admission queue on the service runtime admits all of them, within the count and the turns of [`api-agent-interface.md`](api-agent-interface.md) (“How the node serves a request”), and the console socket, on the core runtime,
offers the same actions to people. The lane comes with v0.4 (design lead, 2026-12-24, AIO-1166), on top of the limits by
request (AIO-1044): until then the API counts connections, listens on its own box only and commands nothing but a
simulator there. It runs on the service runtime; while that runtime stands still, for about 30 s until it is replaced and
for longer after the third, the console socket (from v0.4) is the only route.

## The watchdog chain

1. **The board's hardware watchdog,** driven by systemd (`RuntimeWatchdogSec`, 30 s proposed), on the reference image
   and recommended in the install guide. It catches a hung kernel or a hung service manager.
2. **The systemd service watchdog,** `WatchdogSec=15s`. The node pings at least every 2 s. A miss means the supervisor
   itself is stuck, and systemd aborts the process.
3. **The supervisor** pings only while every core child has shown progress inside its stall limit: each scan thread,
   command authority's lease tick, collection, and the heartbeat of the core runtime. Each runtime has a heartbeat task that
   measures how late it is scheduled; that of the service runtime never stops the ping (“How each runtime is judged” below).
   A store write that hangs is no silence of command authority. The store's
   health condition tells it: it is raised when one change has held the lock for 10 s, of whatever crate, and stands
   until a change is stored, and 10 minutes more ([`node-lifecycle-security.md`](node-lifecycle-security.md), “How a node
   condition opens and clears”). It says that the node takes no new command and that a person has to look, because a restart
   helps against a defect and not against a dead disk. It names the holder. When that is the checkpoint, it says how long
   the log is and that the node goes on by itself; a restart only begins the copying again. Until that condition is built (AIO-1304) the log says it.
   A core stall found here ends the process within about 5 s, with a crash record that names the silent child. While a stop goes on, the ping goes on too, for as long as the stop is inside its four
   minutes: without it the service manager would cut off the releases that still work. Each ping of a stop also asks for
   20 s more (`EXTEND_TIMEOUT_USEC`), whether or not releases make progress, so a unit with
   a short stop limit does not cut them off either (AIO-667).
   **What a stop asks for is always more than `WatchdogSec`** (design lead, 2026-12-26, AIO-667). systemd passes over `STOPPING=1`
   while the unit still starts, so in a stop that comes out of a start the start limit goes on, and each request moves it. When
   the exit hangs there and that limit runs out before the watchdog, systemd asks for a stop of its own. That takes the
   watchdog off, and the process stays until the stop limit of the unit. The build lead's reviewer tried it on systemd 252 with a stop limit of 30 s: the
   process ended 40 s after the last ping with requests of 10 s, and after 15 s with requests of 20 s. A longer request does no
   harm, because the watchdog finds a hang first. As long as the unit has 15 s, the 20 s are a constant. From AIO-553 on, when a person can set `WatchdogSec`, the node asks for 5 s
   more than the period that systemd gives it in `WATCHDOG_USEC`, and for 20 s at least, also when it gives none.
   **A start asks for time as well** (design lead, 2026-12-25, AIO-667). Right before each step of a start, the node asks for the
   limit of that step and 5 s more. The one function that gives a step its limit does it, so a new step cannot be without. Beyond
   the start limit of the unit, only a request that is still running keeps the start alive. A disk that is slow but works is
   therefore not cut off in the middle of a start, and nobody can ask for ever: a step that hangs is refused at its own limit, and the stop
   that follows asks until its own limit at most. When the supervisor hangs, no further request goes out at all, and the service manager ends the node. `READY=1` goes out once, when the
   start is through. From v0.6 the start does not wait for the API, not even for its first try: it is through when every other part is up, and
   the API opens beside them (AIO-1273). So `READY=1` says that the node runs the building, not that its API answers. A node whose store waits for a person, or whose networks are not open yet (AIO-1275), sends it too: it runs, and commands nothing. Who needs the API asks `/healthz`. A start that is refused or broken off never sends it, and while it stops the parts that run already, it asks
   as a stop does.
4. **A service stall never stops the ping.** It restarts or parks the service, or replaces the service runtime.
5. **A hang of the supervisor's own thread stops the ping, on purpose.** It sends the pings itself, and a look at the clock
   that hangs holds it, and an orderly stop with it. Then no ping goes out and no request for more time, so the service
   manager ends the node, during a stop as well (design lead, 2026-12-24, AIO-667). When the look hung before the stop was asked
   for, that takes until the stop limit of the unit, about five minutes: the service manager takes its watchdog off when it asks for
   the stop, and only a ping puts it back. When the look hangs during a start, the start limit of the unit comes before that, which makes about six and a half. No claim is released in that time, and the next start checks them. This is accepted: a
   shorter limit in the unit could cut off the releases of a stop that is well, should its requests for time not arrive
   (design lead, 2026-12-26, AIO-667). When the supervisor's thread ends during a stop, and does not hang, the pings end too and the stop
   is cut off after 15 s. The next start then finds the claims that were not released.
6. **What is said to the service manager, and when** (design lead, 2026-12-26, AIO-667). What systemd does was read in its source, versions
   252 and 257, and not tried.
   - The socket never blocks the supervisor, so a message can be lost when it is full. `READY=1` and `STOPPING=1` stay due and are
     tried again at each look until they are sent. In a start the request for the step that runs stays due in the same way: a start that
     is cut off gets a stop signal, and the node would take that for an orderly stop and release the claims that the run before had
     kept. A ping may be lost, and in a stop a request for time too, because the next comes with the next ping.
   - A start sends no ping before `READY=1`. systemd starts its watchdog at the first ping in whatever state the unit is, so a start
     would then have the 15 s as its limit. A start that is refused or stopped sends pings from then on, as every stop does, and no
     `READY=1` any more, also when one was still due.
   - `STOPPING=1` goes out within a second after a stop was asked for, in one message with a ping and a request for time. Alone it would take
     the watchdog off until the next ping. systemd handles the ping last in such a message, so the watchdog is back at once. Each later
     request for time in a stop goes out together with a ping too, so a supervisor that hangs in the stop is found after 15 s.
   - The request for a step of a start goes out before the work of the step begins.
   - Neither a ping nor a request goes out once the last step of a stop is through or the stop is over its limit. The process has the 15 s
     after its last ping to end. Otherwise the supervisor could keep a process alive that hangs at its very end.
   - The ping follows the supervisor's own judgement and has no rule of its own: it stops in the look that finds a core fault. Outside
     a stop that same look begins to end the process, so the missing ping is only the second line, for an exit that hangs.

**How each runtime is judged** (design lead, 2026-12-26, AIO-539). The two limits are constants. They are no setting, and they do
not follow the stall limit of a part. Both are counted in looks, one second each at most, so a machine that slept ends nothing.

| Runtime | What is counted | Limit | What follows |
| --- | --- | --- | --- |
| Core | The silence of its heartbeat task, which marks at least every 2 s like an idle part | 10 s, as for every core part | A core fault, and the ping stops. The silence counts from when the task is started, also before its first mark and while the node starts. Once a stop is asked for it no longer ends the process, and the ping goes on for the stop |
| Service | The looks since a wake-up last ran on it (“The wake-up”), and not its heartbeat | 30 s | The line at ERROR of AIO-539, and from v0.4 (AIO-1165) on the replacement |

- **Why the service runtime is not judged by its heartbeat.** A runtime whose workers are busy runs a heartbeat late: the
  timer has to fire first, and then the task waits for a worker. In a trial with Tokio 1.54.2 and tasks that block for 1.5 to
  3 s one after the other, the heartbeat was silent for up to three times as long as the wake-ups. Such a runtime is late and not
  frozen, and giving it up would end requests that still get their answer. Any wake-up that runs ends the silence, not only the
  newest one.
- **Two counts, and both stay.** The services are passed over by the newest wake-up: while it has not run, none of them is
  judged. Only the 30 s go by any wake-up. With "any" for both, the API would be judged by its own late heartbeat on a busy
  runtime, and given up while it still answers.
- **A service runtime that stays late is told.** When each wake-up runs and always too late for the next look, the 30 s never
  fill and no service is judged, so even an API that has ended is not started again. After 30 looks in a row in which the services
  were passed over although wake-ups ran, one line at WARN says so. The next one comes only after a look that judged them again.
  Nothing is given up for it: the core goes on, and only access suffers.
- **The heartbeat of the service runtime is a measurement.** It is there for the line of a core fault and, from v0.4, for the
  overload limit (AIO-543).
- **A runtime is no part.** It has no state, no step in a stop and no entry in the journal. The line of a core
  fault names the core runtime, as `core_runtime`, when its heartbeat has been silent for 5 s or longer, beside the part that
  reached its limit first. The marks of a part and of the heartbeat are up to 2 s apart, so in a frozen runtime they need not
  reach the 10 s in the same look: in 2 of 16 freezes that were tried they did not. The line has how late each heartbeat was. A late heartbeat alone has no line of its own.
- **Three runtimes that were given up leave the 10 s alone.** In a trial on four x86-64 cores, a heartbeat on 2 core
  workers was at most 6 ms late while 12 other threads computed without a pause for 8 s. That was not tried on the reference box.

The node heartbeat object on BACnet (question 5) advances under exactly the condition that feeds the ping, from the
same decision of the supervisor, so a wedged core behind a live BACnet responder stops beating. The one
difference is a stop: the ping goes on for the sake of the releases, and the object does not advance while a core part is
silent.

An orderly stop with many claims takes up to about four minutes, which is longer than a usual stop timeout. The node
asks for more time with each ping of the stop (“The watchdog chain”), and the unit's `TimeoutStopSec` is set above the stop budget.

## Restarting the process

A core fault ends the process with an exit code of its own and a crash record in the node store: which child, why, and
the last progress of each core child. The journal's stop entry is in the same change
([`data-and-service-patterns.md`](data-and-service-patterns.md), "One journal envelope"). **The claims are kept** (owner, 2026-12-20, question 1): the process exits without
releasing, and the next start checks each claim as after a planned restart (command authority, "Leases across a
restart" and "What a start does with each claim"), with the start-up grace for the claims of automation. A self-restart takes seconds; releasing first would drop every
override in the building and rewrite it on each core defect. A driver that panics during a write leaves an unconfirmed
write, as command authority defines it, and the start-up check treats it so.

**A planned restart and a stop look the same to the service manager's signal.** It sends the same signal for a stop,
a restart, a host reboot and a package upgrade, so the node never reads the signal for intent: a stop signal is always
command authority's planned shutdown. Claims are kept only when the node is told so in-band and ends the process
itself:

- `node.restart` and the `kelva` tool ask the node, which ends with its own exit code for a planned restart. The unit
  restarts on failure, so the service manager brings it back; the node never asks the service manager to restart its
  own unit, which its sandbox would not allow.
- `kelva-updater` asks over the console socket to stop for an update, a return, a restore or a rollback, naming the
  reason (updater note, [`node-updater.md`](node-updater.md)). The node ends cleanly, the unit restarts on failure only so a clean end is
  not restarted mid-swap, and the updater starts the unit again when its step is done.
- **A person's stop through the node** ends with 0 when nothing is left, and otherwise with an exit code of its own: when a value is left, when a
  second signal cut it short, and when it was not done in time. The unit names that code in `RestartPreventExitStatus=`. Without it the service
  manager would take the stop for a failure and start the node again a second later, since nobody asked it for a stop as `systemctl stop` does
  (design lead, 2026-12-26, AIO-546).

| What ends the process | Claims |
| --- | --- |
| A planned restart (`node.restart`, its own exit code) | Kept and checked at the next start (command authority) |
| A core fault, ending the process from inside; the node's own restart for frozen services, with the same exit code; and a stop that is not done after four minutes | Kept and checked at the next start (question 1) |
| A stop for an update (console request) | Kept and checked at the next start (updater note) |
| A stop for a restore or a rollback (console request) | Released, paced, as at a planned shutdown: the restored or rolled-back ledger replaces the running one (updater note) |
| A stop for a return (console request) | Claims whose value was sent since the switch are released, paced; the others are kept. In the window of a restore or a rollback all are released (updater note) |
| A stop signal: `systemctl stop`, a host shutdown or reboot, a package removal or an upgrade that bypasses the updater | The planned shutdown of command authority: automation claims are released, paced, before exit; operator overrides are listed and released, except those a person chose to leave when stopping through the node |
| Any stop while the store waits for a person, in another box or beside another node of its site ([configuration-identity.md](configuration-identity.md), “A store that starts in another box”; AIO-1275, v0.6) | Nothing is released. The claims may be those of a node that runs. The same holds for one network that is not open yet, or is held after such an answer |

For a restore or a rollback the updater goes on only when the node tried to release every claim, which the node's `end`
line says ("The start log"). Command authority can hang, or have more claims than fit into its limit, and the stop still
finishes inside its four minutes. In every such case the updater abandons the act before the swap, so the store that
knows these claims stays, and the node checks them at its next start. A claim that was tried and is left on a device
which does not answer does not hold the act up: the next start takes it in as a claim that is ending and tries again
([`node-updater.md`](node-updater.md), "The claims of the replaced store").

So a bare stop releases, as command authority asks and as v0.1 does for automation; what changes from v0.1 is that a
person's override survives a planned restart and a self-restart, and a person stopping through the node may leave
overrides in place.

systemd restarts the node after `RestartSec=1s`, doubling to 60 s with `RestartSteps` and `RestartMaxDelaySec`
(systemd 254 and later). It never gives up: no start limit leaves the node down.

**The start log.** Beside the crash record in the store, every start and end is one line in
`/var/lib/kelva/lifecycle/starts.log` (read by the updater, [`node-updater.md`](node-updater.md), AIO-546), one JSON object per line:

- `time` (UTC, RFC 3339; a reader trusts it only as the units, locale and time note says), `boot` (kernel boot id),
  `uptime` (the boot clock at the event, in seconds), `build` (version), `event`, `clean` (on an end) and `cause`
  (short text, at most 200 bytes). An end that a frozen service caused
  (below) also has `frozen_services`, true. For a restore or a rollback the node's own `end` also has `claims_left`, how many
  claims are left, and `claims_not_tried`, how many of them it never tried to release.
- Events: `start`; `opened` (the store opened, with the store's start counter of AIO-457, which links this log to the
  journal); `intent` (a record of who asked for a planned restart or a console stop, and why; it decides nothing about
  claims); `services_frozen` (the node has given up a service runtime); `end`; `failed` (below); `cleared` (a person cleared the stop
  that a restricted start tripped).
- The node writes `start` before it opens the store. One `end` line closes each start. When the node ends the process
  itself (a core fault, a planned restart, a console stop) or stops for a signal, it writes `end` with its cause just before it exits. The
  unit's `ExecStopPost=` then writes `end` from the exit status systemd passes only when the last line for this start
  is not already an end, checked under the file's lock, so a killed node still gets one and no start gets two.
- **The causes of a stop that somebody asked for are fixed** (design lead, 2026-12-26, AIO-546): `stop_signal`, and `console_stop` for a person's
  stop through the node. A stop that a second signal cut short has `_cut_short` after that, and one that was not done after four minutes
  `_not_done`. A stop that the updater asks for has its act as the cause. An end with one of these causes is `clean`, also with exit code 1
  because a value is left, so it does not count toward a restricted start. Only one that was not done is not: something hung there.
- **An end that the service manager calls a failure** has an event `failed` as well. `ExecStopPost=` adds it when the node has written its own
  `end` and the result is neither a success nor an exit code. The end then counts as unclean, whatever its line says: a start that ran
  into its time bound gets the stop signal too, and the node cannot tell. The mark `frozen_services` still holds.
- Each line is one `write` of at most 512 bytes to a file opened with `O_APPEND` and synced. Every writer holds an
  advisory lock on the file. The node keeps the last 512 lines: at start, under the lock, it writes the kept lines to
  a new file and renames it into place, so a reader sees the old file or the new one.
- A line that does not parse (a torn last line after a power cut) is skipped and counted in a health point. A disk too
  full to take the start line never refuses the start: the node logs that to the system journal, starts, raises a
  node alarm once the store opens, and the missing line counts as nothing.
- `kelva-updater` runs as root and reads a file the `kelva` user writes, so it treats the log as hostile input: it opens
  it without following links, refuses a file over 512 lines of 512 bytes, parses each line against the fixed fields,
  skips any line that fails, and acts on nothing but the counts below, the two numbers of claims at a restore or a
  rollback, where a line without them counts as not tried, and in a window the cause of an end, which tells a stop by a
  person from a build that ended by itself. What a forged log can do is bounded: at most make the
  updater return to the previous build or wait in its window for a start, or go on with or abandon a restore that a person asked for. The node's own
  account could cause the same by crashing or by not releasing.

Reading the log, a start that follows a `start` with no `end`:

| Seen at the next start | Counted as |
| --- | --- |
| Same boot id, no end | Unclean |
| A new boot id, no end (a power cut, a brownout, a hardware watchdog reset) | Ended with the host: not counted toward a restricted start. Where the watchdog driver reports that it reset the board, the node raises the lifecycle note's watchdog alarm |

**An end that a frozen service caused is not counted** toward the restricted start (owner, 2026-12-22). There are two such
ends:

1. The node's own restart when three runtimes hang at one time.
2. The end by a core part that fell *silent* while the service runtime had been silent for longer, or while one that was
   given up still hangs. It does not need the 30 s.

A core part that panicked or ended unasked always counts, whatever the services do. The node writes an event
`services_frozen` when it gives a runtime up. After it, an end in the same run that the service manager reports as
`oom-kill` is not counted either, because what was given up keeps its memory (performance budget, “Edge memory, line by line”).

The node's own restart keeps the claims and ends with the exit code of a core fault. It is told by its fixed cause
`services_frozen`. It comes once in 24 hours, read from this log. The 24 hours run on the boot clock within one boot;
across a reboot only the runs' own lengths count, as for the restricted start. Within them the services stay down until a
person restarts the node, and the core goes on. Inside the health window of an update an end that a frozen service caused
counts for the updater like any other: a return to the previous build stops no automation. This comes with the start log
(AIO-541); before it nothing counts ends.

Restart counting reads this file and never opens the store, so the update helper `kelva-updater` (its own unit,
started by a path unit on `/var/lib/kelva/updates/request`; it owns the build switch, the health-window return and the
restore swap, as the updater note defines; owner, 2026-12-20) reads the same counts. An end
inside a post-update health window belongs to that window and is never counted below: `kelva-updater` returns to the previous build after it,
unless it was a planned restart or a person's stop, one that was not done included; the count runs on a committed build and starts afresh after a return; an unclean end inside the 15-minute
window after a return counts, but for one that a frozen service caused, as the updater note says.

**Restricted start** (owner, 2026-12-20, question 2). At start the node reads the start log. After three unclean ends
in 30 minutes, counted since the last `cleared` line and without those of a frozen service, it starts restricted. The 30 minutes run on the boot clock
within one boot; across a reboot no clock can be trusted on a board whose clock has no battery, so only the runs' own
lengths count there, which can make the window look shorter but never longer. One crash never leads to a restricted
start.

A restricted start trips Stop all automation before anything that could act:

1. Write `start`, read the log and decide. This needs no store.
2. Open the store. If the store refuses the start, nothing below can run (see the loop cases).
3. Record Stop all automation as tripped by the node, with the crashes as its cause. There is no start-up grace:
   nothing re-asserts a claim.
4. From v0.6 compare the box and ask for a second node of the site first. While the store waits for a person, there is no sweep (AIO-1275).
   The sweep waits for a network to open for at most 30 seconds from the start: the claims on one that is not open then are listed as not released.
   Otherwise start the driver write half alone and run the release sweep of every automation claim, one network at a time, each
   release handed to the store before and after, with no longer wait for the disk than any end has. A release that panics is caught, the claim is marked in the store as failed to
   release and skipped by every later sweep until a person resolves it, and the sweep goes on. A network whose driver fails to start is marked down, and its
   claims are listed in the alarm as not released.
5. Only then start collection, the scan threads and the services. The core reads, alarms and history run, the API and
   the workspace serve, people's claims are honoured, and a High node alarm names the crashes and every claim the sweep
   could not release. A person who has read the cause clears the stop in the usual way, which writes `cleared`.

Amended 2026-12-20 ([sc-integration-hub.md](sc-integration-hub.md)): a hosted BACnet/SC hub is that network's
transport, so a restricted start brings it up with the driver write half in step 4, before that network's release
sweep. A hub that cannot start leaves those claims on the abandoned-release path, and the alarm names the cause. A
planned restart of the hub for an enrolment change does not count toward parking it.

**Loops that never reach the sweep.** Some crash loops end before step 4, and in them no claim is released. A BACnet
priority slot does not expire by itself (command authority, "The node loses power or crashes"), so the last automated
write stays on the equipment for the length of the loop:

- the store refuses the start (an error of the store itself still refuses the start, as the configuration note keeps);
- a driver panics while it starts, before or during the sweep;
- the sweep itself fails in a way the per-claim catch does not contain;
- until v0.6, the start is refused for the node file or for the head of the site. That is known before the start is counted
  and before any part runs ([configuration-identity.md](configuration-identity.md), “How a start takes the file”), and every
  start after it ends in the same way until a person has put the cause right. Until v0.6 Command closes, the node writes to
  devices on loopback only, so no real equipment holds such a value.

**From v0.6 a refused start releases first** (design lead, 2026-12-25, AIO-1264). It holds for every refusal that comes before
command authority has taken up the claims, but for one of the store itself: the node file, the head or the zone data. A port of
the API that is taken refuses no start any more then (AIO-1273). When the ledger has open claims, the start counts itself, brings up the driver write half and command authority
alone, releases the claims, and then ends with its reason. Its journal entries have its start number, like those of any other
start. Without open claims it leaves no number and no entry. Nothing is published, and no rule, sequence or service runs. These
rules hold for it:

- **Not while the store waits for a person** (AIO-1275). It compares the box and asks for a second node of the site first. If the store
  waits, the start ends with its reason, says so and releases nothing. It has the same 30 seconds for its networks to open.
- **It releases what a stop signal releases,** so people's overrides too, listed and released. The restricted start keeps those,
  because that node goes on running and can end them.
- **It is the sweep of the restricted start:** one network at a time, a hosted BACnet/SC hub brought up for its own network, and
  the same marks for a claim whose release panicked and for a network that hung. What a device did not take, the next start
  tries again.
- **It waits for the look that counts, and for the minimum interval** of each binary or multistate virtual point that it has to
  release (AIO-1284). That interval counts from each start, so a start that ended sooner would never release such a point, however
  often it is tried again. It says what it waits for and asks systemd for the time. A claim that was not sent yet ends, and nothing of
  it is sent.
- **It needs neither the file nor the head.** What the driver needs to reach the device stands in the store with each open claim, as it
  was at the last write: the network with its settings, the address and the place on the device. When the file cannot even say where
  the store is, a start by the service unit takes the store that the lock of the box names (“One node for a box”), and the place that the unit gives for this one case, `/var/lib/kelva/store/`, only when there is no name. It never makes a
  new store there, and a restore that is under way still keeps that store closed. Without such a unit it says that it could not look for claims, so a node started by hand with a broken file never takes the store of another.
- **In the health window of an update it releases nothing,** because the updater goes back to the build before, and that build goes
  on with the claims. The node knows the window by the updater's file `/run/kelva-updater/window.json`
  ([node-updater.md](node-updater.md), "The health window"; AIO-271, v0.12, since there is no updater before). What the new build itself has sent in the window is then
  treated as after a crash of that build: the build that comes back releases it. After the window, and at the start that a return
  makes, the start does release: nobody else would.

From v0.6 on, the service unit therefore must not check the file or the site before the node starts
([configuration-identity.md](configuration-identity.md), "The node settings file is kept small").

A step after that which can refuse a start for a reason of its own comes after command authority has taken up the claims
from before. The node saves the program and the binding that it is about to run there, right before the scan threads. A
store that refuses them ends the start as any late step does: the parts that run stop in order, and the stop releases the
claims. A stored program that is damaged does not refuse the start: its rule is parked (AIO-282).

Before the sweep starts a network's driver it records that network as sweeping in the store, and clears the mark
when the network is done. A start that finds a network still marked, because the process died there, skips that
network and lists it in the alarm, so a single bad network cannot keep the others from being released. Where the store itself refuses, the node can release nothing: the field
relies on the node heartbeat object falling silent and on each device's own fallbacks, and the only signals are the
system journal and the console screen. The install guide says so, and the commissioning checklist asks that each
commanded device's own fallback be confirmed.

**One node for a box** (design lead, 2026-12-26, AIO-1274, from v0.6). The store lock keeps a second node off the same store. It does
not stop one with a store of its own, made from a copied configuration. Such a node would command the same equipment, and a port that is
taken does not stop it either: it waits, and takes the port when the first node restarts, which then cannot release its own claims.

- **The lock** is one of the operating system on the open file `/var/lib/kelva/lifecycle/node.lock`, like the store lock. It is on the disk, beside
  the start log, because values on the equipment outlive a power cut too. The node takes it before
  it writes to the start log or opens its store, and holds it until the process ends, however that ends. No child process inherits it. The place is a
  constant. No key and no variable changes it, and there is no second place to fall back to, because two nodes with two places would not meet.
- **Every node with a network that is not on loopback needs it,** and so does a start whose node file cannot be read. A
  node that has only loopback takes none, so several can run side by side for tests. When only the store shows such a network, in an open
  claim or in a revision published later, the node takes the lock before it opens that link. Without the lock the link stays down.
- **The file names the store of its node,** by the real path of the database file, as in the mark of the store. A node with another store is refused while
  the name is there, also when the lock is free. So nobody takes over while the first node restarts, is updated or restored, or after a crash or a power cut.
  **No stop takes the name out.** Only a person does, with the command that a refused start names. That is one command when a site really changes to another store.
- **The name is written right before the first link opens,** into the same file, and synced. The node never replaces the file, because the lock is on it. So a first start
  that is refused, as for a mistyped `path`, leaves no name. A start never writes a name again that is its own already: a crash in the middle would leave none.
  A name that is empty or cut off counts as none. When the disk is too full to take it, the node goes on, because the lock holds while it runs, logs a line at WARN and tries again at each look.
- **A start that finds no name waits 20 s** before it takes the lock, and then reads the file again. A node that runs has put its name back by then. When the path leads to another file
  after the wait, the wait begins again. It comes at the first start of a box and after a person has emptied or deleted the file. A stop that is asked for ends it.
- **A start that does not get the lock is refused and releases nothing,** also one that would release first (AIO-1264). It leaves no start number, no journal
  entry and no line in the start log. It ends with an exit code of its own, and `ExecStopPost=` writes nothing for that code: the last start in the log can be that of the node that runs.
  Its line names the lock and the store in it, and says to stop the other
  node in the ordinary way. Only when the lock itself is free does it add how to empty the file (`truncate -s 0`), for a node that is gone for good or a store that was moved. It never
  says to delete the file: the lock is on the open file, so a second node would make a new one and lock that beside a node that still runs.
- **The node looks at its lock every 10 s,** from the moment it has it. When the path no longer leads to its own open file, or a name that it wrote is gone, it puts that right: it makes the file
  again or takes the one that is there, locks it, writes its name and logs a line at WARN. A High node alarm names the other store when another node holds the new file, since both then
  reach the equipment, or when the new file holds the name of one, whose values may still be there. The node does not stop by itself, because it cannot know which of the two is the right one.
  The look has a thread of its own, since it can hang with the disk. Then it holds up neither the supervisor nor a release, no second one starts beside it, and after 30 s there is a line at WARN.
- **A box without the package** has no `/var/lib/kelva/lifecycle`, and the node cannot make it without root rights. The start is refused, and the
  line gives the command that makes it, which is needed once. A directory or a file that belongs to another user refuses the start as well.
- **What works on a store and reaches no device,** such as `kelva-node restore`, takes no lock.

It does not cover another box, or a container with a file system of its own. One way for a copy to take over is left: a person empties or deletes the file while the first
node is down, or deletes it and that node goes down before its next look. A model of two nodes with every order of starts, stops, crashes, power cuts and files deleted or
emptied (2026-12-26) finds no other, and no order in which both reach the equipment. It has no clock and takes a look for done within the 20 s. A small script on Linux has tried
the lock itself (2026-12-26): a second process is refused, another user cannot open the file, also as a member of the console's group,
and the lock is free after `kill -9` although a child process still runs. The name, the wait and the look have not been tried.

## Overload

Work is protected in this order and shed from the bottom:

1. Releases, the stop switches, lease renewals and expiries.
2. Field reads of bound points, and frames of active sequences.
3. Alarm evaluation and the journal.
4. Fault rules and history writes; history writes down its gaps.
5. API reads and streams, notifications, reports, diagnostics, graph builds and live logic reads ([graph-views.md](graph-views.md)), agents.
6. Replay runs, the first thing shed: a running one is paused, and a new one is refused with the reason ([histories.md](histories.md)).

Each signal is a health point: how late each runtime's heartbeat runs, worker busy share and global queue depth from
Tokio's stable runtime metrics, scan load, queue depths and drop counts, writer lag, and memory against the unit's
`MemoryHigh`. When the service runtime runs late past a limit, the API answers new calls of the last two groups (replay, reads, streams,
reports, diagnostics, graph builds, and agents' calls other than releases) with `503` and `Retry-After`, the outbox
holds notifications in its bounded queue, slow stream readers are cut off as the API note already says, and the
reserved lane still passes.
`MemoryHigh` throttles where the limit is in force ([`node-lifecycle-security.md`](node-lifecycle-security.md), “The
service unit”). The node compares its own resident memory with that figure itself, so without the kernel's limit it
still raises a node alarm and drops what it can rebuild (graph query cache, history read
cache). `MemoryMax` with `OOMPolicy=kill`, where it is in force, ends the whole unit, which then restarts like any core fault. The scan
threads keep their own shedding order (AIO-7).

## Managing and watching the parts

A child is in one state: starting, running, backing off, stalled, stopping, parked by the supervisor, parked by a person,
or stopped by a person.

| From | Event | To |
| --- | --- | --- |
| Starting | Reports ready | Running |
| Starting | Fails or panics while starting | Backing off; it counts as a restart |
| Running | Panics, ends unasked, goes silent past its stall limit, or trips the store guard by its own doing | Stalled, then stopping, then backing off |
| Any but parked or stopped, and but for a start that has taken no runtime yet | Its runtime was given up | Backing off, with the cause `runtime_frozen`, until the new runtime is built, and it counts as no restart. After the third that hangs it stays there |
| Stalled | Marks progress again before it is being stopped | Running |
| Backing off | Its wait ends | Starting |
| Backing off | The restart limit is reached, or it was the second trip of the store guard by its own doing inside the window of the restart limit (never the API or the log writer) | Parked by the supervisor, with a High node alarm |
| Running, stalled or starting | It fails in any way, and only a person starts it again (from AIO-553) | Parked by the supervisor, with a High node alarm |
| Backing off | The API or the log writer has reached the restart limit of a service | Stays backing off, 60 s at most; for the API a High node alarm |
| Any but stopped | A person parks it (never the API or the log writer) | Parked by a person: it stays down across a restart of the node |
| Running | A person stops it (never the API or the log writer) | Stopped by a person: down until a person starts it or the node restarts |
| Parked (either) | A person unparks it | Starting, with its restart window and back-off reset |

Parked by a person and stopped by a person differ in one thing: a park outlives a restart of the node and a stop does
not. A part parked by the supervisor gets a fresh start when the node restarts, because the restart is its new chance.

| Surface | What it gives |
| --- | --- |
| Health points per part (AIO-1303) | State, restarts in 24 h, last cause, age of the last heartbeat, queue depth and drops, abandoned threads |
| Node alarms | A service parked (High); the API failing more often than the restart limit of a service allows, or not open 60 s after a start (High); a service runtime that is frozen, or from v0.4 on given up (High, for as long as its threads hang); a service restarted more often in a day than its limit allows (Medium); another node that has the lock of the box (High); a restricted start (High); the lifecycle note's process alarm, unchanged (any watchdog restart, or three starts of any kind within an hour, planned ones included); the store lock guard tripped (Medium) |
| API operations | `parts.list` and `parts.get`; `parts.restart`, `parts.park` and `parts.unpark` for a service; `node.restart`, a planned restart that keeps claims; `node.diagnose`, every part's state and counts for the support bundle |
| The `kelva` tool and the console screen | The same over the console socket, so a node whose HTTP API is wedged can still be read and steered at the box or over SSH |
| The workspace | A node page with a row per part, its state and the actions the person may take; a banner while a service is parked |

Reading part state is a read right. Restarting, parking or unparking a service needs the Administer node right
(settings and rights note, [`settings-and-rights.md`](settings-and-rights.md)); `node.restart` needs it with a fresh sign-in. A core part has no restart of its own, by design: the way to restart command
authority is to restart the node. **Agents** read part state and may recommend an action; they cannot act on a part
(owner, 2026-12-20, question 3), because part control is an administer operation.

## Failover and what the field sees

The standby pair stays after the first release, for the fencing reason in the lifecycle note. The failover of a Kelva
site is the field controller: when the node goes, its leases lapse and each controller runs its own logic.

- **A node heartbeat object** on the node's minimal BACnet device (AIO-191; built under AIO-547, v0.6 Command), a value the node changes every few
  seconds, lets a controller program or a BMS see within seconds that the node is gone, without waiting on a lease
  (question 5, decided 2026-12-20: yes). It changes only when the watchdog ping is sent ("The watchdog chain").
- The bench measures the time from a core fault to the first accepted frame after the restart, beside the cold-spare
  restore time the lifecycle note asks for.

## Untrusted heavy work

Parsing an imported BMS export, decoding an uploaded image (a photo or a floor plan, one at a time,
[`file-store.md`](file-store.md)) and, from v0.12, reading the advisories of a release file
([`releases-and-channels.md`](releases-and-channels.md)) meet hostile input that a bound in code does not always catch. They run in a short-lived child process of the same binary, with a memory and time limit, no network
and no access to the data directory, from v0.4 Serve (owner, 2026-12-20, question 4). It gets its input and answers
over one local connection.

**The lock needs two layers** (design lead, 2026-12-23). The board maker's kernel on the edge reference board has no
Landlock (its 6.12 and 6.18 configurations), and a child of the same user can there still read the node's memory or
lower its limits. So:

1. The child locks itself before it reads the first byte: no new privileges, an address space limit, a system call
   filter, and Landlock where the kernel has it. The filter is built with `seccompiler` (owner, 2026-12-23), which needs
   no C library and no `unsafe` in the node. On x86-64 a trial program could open no file, make no socket and start no
   program after its filter was on. The calls differ on ARM64, where nobody has tried it: AIO-544 shows it there too. `apply_filter` holds for the calling thread only, so the
   child installs it before it starts the thread that watches the clock, or uses `apply_filter_all_threads`.
2. It runs as a system user of its own. A process that the node starts keeps the node's user, so the service manager
   starts this one: a socket unit, `kelva-parser.socket` with `Accept=yes`, and a templated unit behind it with
   `DynamicUser=` and `PrivateNetwork=`. It is then no longer the node's own child, and its purpose is unchanged.

**The second layer is a plan and not a fact.** Nobody has tried it. AIO-544 tries it first, and when it fails the work
stops there and this section is settled anew. What it has to show:

- **What ends the child.** The node can neither end it nor read how it ended. The node sends the limits in force at the
  head of the input, and the child sets them on itself before it reads the file: the memory limit as an address space
  limit, the time limit as a clock that a second thread watches. That thread also ends the child when the connection
  closes, which is how the node cancels a parse. The unit has fixed bounds behind that, at the top of the ranges under
  "Settings". The edge reference board does not enforce a unit's memory limit by default, so the trial counts only with
  the kernel's memory controller off.
- **What a clean end is.** An answer counts only when it is whole: its length, its digest and a closing word. Everything
  else is the same typed refusal, and it is counted. The node reads the answer as hostile input all the same.
- **How many at once.** One. The node keeps the queue. The socket unit allows two (`MaxConnections=2`), so that a child
  which is still ending does not turn the next one away.
  When both are taken, by children that do not end, the answer is "no parser is free": an error of its own that says to
  try again, and never the refusal of a bad file.
  The one turn belongs to the service runtime. When that is given up, its connection stays open and its child runs to its
  own time limit, while the new runtime may start a second one: that is the second place.
- **Who may connect.** Only the node: the socket belongs to `kelva` with mode `0600`.
- **Without the unit.** An installed node refuses the file with a typed error and never falls back by itself. The error
  names the way out: a key in the node settings file, `"parser": {"without_unit": true}`, which only a person at the box can
  write and which is off by default. The node then starts the child directly, with the first layer alone, and its status
  and node page say so for as long as it holds. Before v0.5.2 no package installs the unit, so a preview node needs that
  key to import a file. The key only says what to do where there is no unit. Where the unit is there, the node uses it,
  and the status says that the key is no longer needed. The gate's tests start the child the same way.
- **On a system that is not Linux** there is no system call filter and no Landlock, so the child is only a process of its
  own with its limits. The same key allows it, and the status says that the child is not locked. Such a node is for
  development and is not supported at a site.

Its tests run with Landlock turned off.

**One other thing leaves the process, later: a driver plugin** (owner, 2026-12-23). Its runner lives as long as its
network and has the same two layers ([`driver-plugins.md`](driver-plugins.md)). Its loss takes that network
down, as "Failure classes" says, and it is ended before the node when memory runs short. It is never a core fault and is not counted as an unclean end of the
node. Nothing else leaves the process.

## Settings

Every figure in this note is a default, not a constant (owner, 2026-12-20: sensible defaults, and room for integrators
and administrators to work off them). The stall limits of the core parts, the stop limits of all parts and the store lock
guard are the exception: they stay fixed until AIO-553 decides otherwise. The limits of the two runtimes are constants and no part of that question (“How each runtime is judged”). Each other one is a box setting (settings and rights note, [`settings-and-rights.md`](settings-and-rights.md)): kept in the node
store, changed live through the API by a person with the Administer node right (this group's Change settings right), journaled, and shown on the node page
beside its default. Every change in this group is an authority change (settings and rights note, safety groups): it also needs
Administer access, a fresh sign-in and a written reason, because a list or a choice such as what a restricted start
stops has no safe direction. None of them widens remote reach, so a remote Administrator may change them under those rules. Agents change no
setting. A setting has a floor or a ceiling where going past it would let a
fault reach the equipment or hide one; a value outside it is refused with the reason, never clamped. Three kinds of figure differ in how they take effect, marked in the last column:

- *Live*: the supervisor reads it at the next decision.
- *Unit*: the node's own systemd unit reads it (`WatchdogSec`, the restart delay, `MemoryHigh`, `MemoryMax`). The
  node runs sandboxed and cannot write a unit file, so it records the wanted value and `kelva-updater` writes the node
  unit's settings drop-in through its `limits` act, checked against the bounds again, before the next restart; until
  then the node page shows the value in force and the value wanted.
- *Install*: a host setting (the hardware watchdog). The node shows it and never changes it; the install guide and
  the reference image set it.

| Setting | Default | Bounds | Per part | Takes effect |
| --- | --- | --- | --- | --- |
| Restart limit of a service; for the API only when its alarm is raised | 3 in 10 minutes | 1 to 20, in 1 to 120 minutes, and only so that a service which keeps failing is parked: with the stall limit and the back-off they keep a rule ([settings-and-rights.md](settings-and-rights.md), “Rules over several settings”), so with the other defaults 20 restarts need more than 30 minutes | Yes | Live |
| Back-off of a service | 1 s doubling to 60 s | First 0.1 to 30 s; ceiling 1 to 900 s, for the API 60 s at most | Yes | Live |
| Restart rule of a service | Always | Always, or by a person; for the API and the log writer always (“A service that only a person starts again” below) | Yes | Live, from AIO-553 |
| Stall limit of a service | 30 s | 10 to 600 s, for the recorder from 18 s. One failed try at a busy store takes 7.3 s, its wait and its own work together, and an idle wait of up to 2 s may follow before the next mark. The recorder's stays above its stop limit, because a disk may hold it up for that long | Yes | Live |
| Stop limit of a service | Its own, each with its reason in the code: 17 s for the recorder, 12 s for the API, 8 s for the state writer, 1 s for the loader | Fixed until AIO-553. A service then never gets less than its own work at a stop needs, and a longer limit makes the whole stop longer | Yes | Live |
| Store lock guard for a service | 2 s | Fixed until AIO-553. Then 0.5 to 4 s, always under the store's longest wait of 5 s, and only as long as two tries of the recorder and one of the state writer still fit into their stop limits, which today ends at about 2.2 s | Yes | Live |
| Restricted start | 3 unclean ends in 30 minutes | 2 to 10 ends, in 10 to 240 minutes; cannot be turned off | No | Live |
| What a restricted start stops | Stop all automation | Stop all automation, or Stop agents only | No | Live |
| systemd `WatchdogSec`, ping interval | 15 s, 2 s | 5 to 60 s; ping at most a third of it. What a stop asks for follows it (“The watchdog chain”, item 3) | No | Unit |
| systemd restart delay | 1 s doubling to 60 s | First 1 to 30 s; ceiling 10 to 600 s; never a limit that leaves the node down | No | Unit |
| Hardware watchdog (`RuntimeWatchdogSec`) | 30 s on the reference image | Off, or 10 to 300 s | No | Install |
| Runtime sizes | Core 2 workers; services the rest, at least 2 | Core 1 to 4; services at least 2 | No | At the next start |
| Overload limit for the API | Service runtime late by 250 ms | 50 ms to 5 s; the reserved lane cannot be turned off | No | Live |
| `MemoryHigh`, `MemoryMax` | From the hardware class (performance budget) | `MemoryHigh` below `MemoryMax` | No | Unit |
| Parser child limits | 512 MB, 60 s, no network | Memory 64 MB to 4 GB, time 5 to 600 s; network never | Per parser | Live: sent to the child with each file |

**A service that only a person starts again** (design lead, 2026-12-26, AIO-549). With the restart rule “by a person” the first
failure parks the service, with the High node alarm, and the node goes on. That holds for a failure of any kind, one at the
store too: the choice gives up that a slow disk parks nothing. A restart of the node starts the service too, whoever or
whatever restarted it, as it does with every part that the supervisor parked; who wants it down for longer parks it. When the service runtime is replaced, the service is started on
the new one like the others, because that is no failure of its own, unless it is parked or stopped already. AIO-553 declares
the setting and builds this. Until then no service may have the rule `Never` that the core parts have, because the node stops when such a part
ends. A third choice, “only after an unasked end”, is gone: a service that ends when it was asked to stays down anyway.

A part parked by a person stays parked across a restart of the node; a part parked by the supervisor gets a fresh
start, because the restart is its new chance.

## Build plan

Until a service has the restart rule, v0.1's rule stands for it: when it ends unasked, the node stops in order and releases every claim.
A core part that ends or hangs ends the process with its claims kept (AIO-758).

| Issue | What | Milestone |
| --- | --- | --- |
| AIO-538 | The supervisor, child specifications, heartbeats, abandoned workers and threads, the part states | v0.2 Core |
| AIO-539 | Two runtimes, one for the core and one for the services. Built after AIO-540, AIO-756, AIO-1114 and AIO-1115 | v0.2 Core |
| AIO-1165 | A frozen service runtime given up and built again. Built after AIO-539 | v0.4 Serve |
| AIO-1166 | The reserved lane of a release. Built after AIO-1044 | v0.4 Serve |
| AIO-540 | The store guard: service writes without closures, the 2 s interrupt before the commit, a generation for each service writer, the typed busy error for raising writes | v0.2 Core |
| AIO-553 | Box settings for every figure here, the Administer node right, the unit drop-in through `kelva-updater` | v0.4 Serve |
| AIO-758 | The exit for a core fault, the wake-up, the recorder and the API declared as services. Built before AIO-1111, AIO-756 and their followers | v0.2 Core |
| AIO-1111 | The handle to command authority that closes with its part. Built after AIO-758 and before AIO-1114 | v0.2 Core |
| AIO-756 | Restart, back-off, park, threads that hang and the helper of a start, with the loader as the first service; a program that hung the loader. Built after AIO-758 | v0.2 Core |
| AIO-1114 | The API comes back: never parked, the socket that the node keeps, a lost worker, a new handle for each start. Built after AIO-756 and AIO-1111 | v0.2 Core |
| AIO-1115 | The fault recorder comes back: what waits outlives the thread, and whose doing a trip of the store guard was. Built after AIO-756 and AIO-621 | v0.2 Core |
| AIO-667 | The systemd ping | v0.2 Core |
| The updater's first piece, its own issue | `kelva-updater`'s units, request channel, lock, result and `limits` act, which write the node unit's drop-in (owner, 2026-12-20); installs and rollback stay with AIO-546 in v0.12 First release | v0.4 Serve |
| AIO-542 | The `parts.*` operations, `node.restart` with its exit code, `node.diagnose`, the console | v0.4 Serve |
| AIO-543 | Overload signals and `503` on the API | v0.4 Serve |
| AIO-544 | The parser child process | v0.4 Serve |
| AIO-541 | Crash records, the start log, the start order and restricted start | v0.6 Command |
| AIO-1264 | The release of the claims from before when a start is refused | v0.6 Command |
| AIO-1274 | One lock for the whole box, and the name in it | v0.6 Command |
| AIO-1279 | No release waits for somebody who reads the claims | v0.6 Command |
| AIO-1280 | Many ends wait for a slow disk no longer than one | v0.6 Command |
| AIO-1284 | A start after a crash writes no released value back | v0.6 Command |
| AIO-1281 | Many claims that end together are released in time at slow devices too, and what a stop allows for that | v0.6 Command |
| AIO-1273 | A start of the node that goes on when its API cannot open | v0.6 Command |
| AIO-547 | The node heartbeat object | v0.6 Command |
| AIO-545 | The node page in the workspace | v0.8.1 Operate |

Restricted start lands in v0.6 Command, the milestone that first lets the node write to a device off loopback; before
it, a crash loop can leave no automated write on real equipment.

## Proving it

A fault-injection kit in test builds makes any child panic, stall, block a worker, hold the store lock or grow its
memory. Each issue that adds a child ships its tests with it. The bench proves at each milestone that a stalled or
panicking service never stops a lease renewal, a release or a frame; that a core stall restarts the process in the
stated time with claims kept, also when the part holds its lock; that a stop asked for meanwhile ends inside its
limits; and that a restart loop ends in a restricted start. Named scenarios: a service closure-free write cannot hold the
lock past the guard; an abandoned writer that wakes is refused by its generation;
a slow commit of a service keeps its answer and trips nothing; a slow change of a core part stops nothing; a stop
signal releases automation while a planned restart and a console stop keep every claim and a return stop after an update releases only what was sent since the switch; a restricted start releases before collection starts; a driver
that panics in the sweep leaves the other networks released; a power cut, a torn line and a full disk do not trip a
restricted start; a suspended host is not read as every core child stalled; the heartbeat object stops with the ping; one blocked worker,
on either runtime, stops no timer; every service worker blocked leaves claims, frames and releases running, and from v0.4 the API
answers again on a new runtime; with three hanging the core still goes on; a request or a schedule that was given up and
wakes later sends no write and publishes nothing, also when its service was parked, and the same request with the same key
is carried out by the new API; a reset of a stop switch that comes after a new trip is refused; ten failures of the API in ten minutes and it
comes back; a fault event that waited for a hung commit is stored once; an end that a frozen service caused never leads
to a restricted start, and a panic of a core part beside a hanging runtime does; a start after a crash with the port of the API taken, its address not there yet,
or its first opening failing or hanging keeps and renews the claims, sends `READY=1`, and the API answers by itself once the cause is
gone; an address that arrives 20 s after the start raises no High alarm; a second node with a copied configuration, whichever ports it changes, is refused
and sends nothing, also while the first restarts after a crash; a copy that is tried again and again
stays out through a `systemctl restart`, a restore, a rollback and a power cut of the first; a lock file that is deleted or emptied under a running node is put right
before a waiting copy can take it; a node file that breaks after a crash still releases from the store that the lock names.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | When the node restarts itself after a core fault, what happens to the claims? | Keep them for the start-up check | Decided 2026-12-20: keep |
| 2 | What happens when the node keeps crashing? | Restricted start after 3 unclean ends in 30 minutes | Decided 2026-12-20: restricted start |
| 3 | May an agent restart or park a service? | No: read and recommend | Decided 2026-12-20: read and recommend only |
| 4 | Do parsers of untrusted files run in a child process? | Yes, imports and uploads, from v0.4 Serve | Decided 2026-12-20: yes |
| 5 | Does the node publish a heartbeat object on BACnet? | Yes, in v0.6 Command | Decided 2026-12-20: yes, in v0.6 Command |

## Options rejected

| Option | Why not |
| --- | --- |
| Keep v0.1's rule: any part that ends stops the node | Every service defect becomes a restart of the node and, through the orderly stop, a release of every claim |
| OTP's default escalation, where a child out of restarts takes its parent down | For a supervisory node the climb costs every subscription and a frame of evidence on every fault rule; a parked service is an alarm instead |
| Each service in its own process | Against the one-binary decision, and every value would cross a process boundary; kept for untrusted parsers and, if a loader ships, for driver plugins |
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
