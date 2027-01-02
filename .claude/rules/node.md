---
paths:
  - "crates/kelva-node/**"
---

# kelva-node: the process, its parts and its life

Source: `supervision-recovery.md` (AIO-537), `node-lifecycle-security.md` (AIO-177),
`configuration-identity.md` (AIO-17), the budgets per hardware class in `performance-budget.md`
(AIO-393) and the owner decisions recorded on them. If a rule here disagrees with a note or a later
decision, the note wins, within the limit that `AGENTS.md` sets: tell the lead so this file is
corrected. `base.md` loads beside this file and holds the store, the registers and the logs.

A rule here binds code that exists, or code that the next releases add. The detail of a later release
waits in its note, in the table at the end: read that note before you build a part of it. The words
move in here with the code of that release.

## The node

- `kelva-node` is the only crate that wires the others together.
- Four kinds of data: node settings (a small JSON file per box, TOML until AIO-1126, only what the node needs before
  its store opens; console only), site configuration (revisioned,
  one stream with section digests), secrets (encrypted, referenced by id) and operating state. The
  store is the authority; the site directory of JSON files is a two-way view.
- A restored node starts with automation stopped and writes off until an administrator resets them. From v0.6 a store in
  another box, or beside another node of its site, commands and releases nothing until one confirms (AIO-1275).
- Packaged for x86_64 and arm64 Linux, systemd with a watchdog. HTTPS on the management interface
  only, BACnet/IP on the field interface; no plain HTTP, no metrics port, nothing outbound required,
  no telemetry ever. The update check is off by default.

## Supervising the parts

- Every running part is a child of the one supervisor in `kelva-node`, declared with its class
  (core, service or job), restart rule, restart limit, back-off, stall limit, stop limit and group.
  The figures (3 restarts in 10 minutes, 1 s to 60 s, and the rest) are defaults: each is a box
  setting with bounds, listed in the note's "Settings" table, read at each decision. The stall limits
  of the core parts, and until AIO-553 the stop limits of all parts and the store lock guard, are constants. A child marks progress on its heartbeat; a silent child is
  stalled. An idle wait marks at least every 2 s; a core part's stall limit is 10 s, a service's 30 s. The store has no heartbeat.
- `node.part.changed` journals a part's change of state, except those of an ordinary start or stop. An entry the
  store cannot take is logged and counted in the next one; a minute later one with the state of then is tried
  (AIO-745). At most one entry a minute for each
  part, with the count of those held back; ended unasked, its own trip of the store guard, parked and stopped by a
  person go at once.
  A part without a restart limit has one entry an hour from its fourth end in an hour on, and so has a service for the
  restarts after a silence at the store, which do not count toward its limit (AIO-1114).
  At most 8 entries of one part wait for the store; a ninth is refused as by a full queue (AIO-1114).
  The look and a stop never wait for the store.
- One clock trust state (AIO-83): synchronised with an error of at most 5 s, or so within 7 days in this boot
  with no step over 2 s, or, until the first sync of the boot, set from a battery-backed clock with no step over
  2 s since. The chip is judged once, at the first look of the boot, and the answer is journaled, a no as well: its
  own time is at most 30 minutes from the system clock, and the earlier of the two is not before the build date (the
  commit's time; a build without one trusts no chip) and at most 30 minutes before the newest entry, by sequence
  number, of an earlier boot. No service decides on its own.
- A core fault ends the process with a crash record and keeps every claim; the next start checks
  them. The supervisor's own thread takes that exit (code 3) and sends the watchdog ping: no lock of a part, no wait
  for the store without a limit. The tasks that wait for a stop or run it take no lock of a part either: such a read runs where it can
  be given up at a limit. A stop reads the driver's health itself; the log and the services take the copy (AIO-539).
  Once a stop is asked for, a silent part no longer ends the process; the supervisor does so
  only when the whole stop passes its limit (all steps and 10 s, about four minutes). A service fault restarts the service in place; past its limit, or at its second own trip of the
  store guard inside the window, it is parked and the core runs on. Silence at the store counts for the back-off alone.
  A second thread of one service that hangs at the same time parks it; the API and the log writer may have three. A helper opens the
  connection and starts the thread. A start that hangs on the store is no failure and gets no second helper. A
  replacement never calls `Store::open`. From v0.6 a start of the node goes on when its API cannot open (AIO-1273), and `/var/lib/kelva/lifecycle/node.lock` lets one node of a box reach real equipment: it names that node's store, only a person takes the name out, and a node on loopback needs none (AIO-1274). The API is never parked, by anybody: back-off
  to 60 s, and the node keeps its socket and the count of its commands. Only its starts that hang count toward the
  three; a task that keeps a worker stops no start. The supervisor wakes each runtime at every look, so one lost worker stops no timer.
  The core runtime is judged by its heartbeat, 10 s from when its task is started, and its silence is a core fault. Services are passed
  over while the newest wake-up has not run. A service runtime on which no wake-up at all has run for 30 s, whatever its heartbeat says, is given up and built anew, on a thread of its own and never on the supervisor's, three hanging at most (from v0.4.3, AIO-1165; until then a line at ERROR says it and the API stays away); the process goes on. A frozen
  service never stops automation: such ends do not count toward the restricted start (owner);
  a panic of a core part always counts. Its services start on the new one; one with its own thread (recorder, log
  writer, schedule evaluator) is not touched. Each start of the API or of a service that commands gets its own handle to command
  authority, closed as soon as it has ended or is given up, also when it is parked: only a release, the trip of a stop
  switch and, from v0.4, an act that only takes authority away (AIO-1091) pass, the rest is refused, a reset too, and
  its key is free again (AIO-1111). What waits for a service outlives its thread (AIO-756, AIO-1115). A job is cancelled at its deadline. Never release claims on a self-restart.
- Claims are kept only when the node ends the process itself after an in-band request:
  `node.restart` (its own exit code; the unit restarts it) or the updater's console stop for an
  update. A return from an update releases those whose value was sent since the switch; a restore, a rollback and a return from one release all. A stop signal is always a
  planned shutdown: release automation claims, list operator overrides. Never read intent from
  the signal. One `end` line per start: the node writes it when it exits itself or stops for a signal, else
  `ExecStopPost=`. A person's stop through the node that leaves a value or is not done has an exit code of its own, in `RestartPreventExitStatus=`.
- A lease renewal never writes the store.
- Three unclean ends in 30 minutes start the node restricted, with Stop all automation tripped by
  the node. In a restricted start, record the stop and run the release sweep with only the driver
  write half running, before collection, the scan threads and the services; no start-up grace. The
  unit never gives up restarting. The start log is hostile input to its root reader. From v0.6 a start that is refused for
  the node file, the head or the zone data releases the claims from before first, but not in an update's health window,
  which the updater's `/run/kelva-updater/window.json` names (AIO-1264). So the unit has no `ExecStartPre=` check.
- Core and services run on two Tokio runtimes; the console socket is on the core one. The ping goes out only
  while every core child shows progress, or a stop is inside its four minutes.
- Before each step of a start the node asks systemd for that step's limit and 5 s more, in the one function that
  sets it. `READY=1` goes out once the start is through, no ping before it. `READY=1`, `STOPPING=1` and a start's
  request stay due until sent. A stop's first message has `STOPPING=1`, a ping and a request; nothing goes out after its end or limit.
  A stop asks for more than `WatchdogSec`.
- The node heartbeat object advances only when the watchdog ping goes out.
- The API and the log writer are never parked or stopped by a person (`part_not_stoppable`). The log writer: after three abandoned
  threads that hang at one time it is wedged, journal only, with a High alarm, until `parts.restart` or a node restart.

## What is told of networks and devices

- `node.network.health_changed` and `node.device.health_changed` tell the worst state of the last ten minutes, by the rule
  `kelva_base::told_state`: one entry when a trouble begins and one when it is over, however often it comes and goes
  (`docs/design/troubleshooting-toolbox.md`, "Health events on the timeline"; AIO-1316). A trouble is told once, where it
  is: a device whose network is down is not known.
- What is told and is not online or up is a row of `node_told_health`, written in one change with its entry, on the condition that
  the row is as it was left. Nothing is told before the rows were read. After a try without an answer the row is read before anything
  of that subject is tried; a row that somebody changed by hand makes everything begin anew from the rows.
- A row that cannot be read is taken away in a change of its own, right after a reading that succeeded, before anything is told of
  its subject. A table that cannot be read loses no row, and nothing is told. Each look reads once at most.
- A late entry has the stamp, the network and the evidence of the look that told it.
- Nothing runs this yet: the service comes with the next piece of AIO-1316.

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.4 Serve | Sign-in, roles, the last-administrator rule and the owner-held site | `configuration-identity.md`, `settings-and-rights.md` |
| v0.4 Serve | The one decision function with Cedar behind it | `configuration-identity.md`, `settings-and-rights.md` |
| v0.4 Serve | The one crypto policy, the key register (v0.4.3) and the data key | `certificates-and-keys.md` |
| v0.4.3 Run | `kelva-updater`, the one root helper: its units, request channel and limits act; installs at v0.11.4 | `node-updater.md` |
| v0.4.3 Run | The parser child for untrusted files: its two locks, its own unit and user (AIO-544 tries the unit first) | `supervision-recovery.md`, "Untrusted heavy work" |
| v0.5.3 Install | The Debian package, a full bundle and its restore on a clean box, for a node that only reads; its store is layout number 1 | `node-lifecycle-security.md`, `configuration-identity.md` |
| v0.9 Notify | The one outbox, and what may leave the node | `notifications-escalation.md`, `site-link.md` |
| v0.11.3 Assistant | The assistant beside the node: its socket, group and unit | `assistant-process.md` |
| v0.11.2 Harden | The node authority and the signing key pair; certificates from a site CA | `certificates-and-keys.md` |
| v0.11.4 Update | The rest of the package and of the bundle and restore; the terminal screens at the box (v0.12) | `node-lifecycle-security.md`, `terminal-screens.md` |
| v0.11.4 Update | Signed releases and the early check; the conversion chain (v0.12) | `releases-and-channels.md`, `configuration-identity.md` |
| v0.13 Link | The site link | `site-link.md` |
| v0.17 Integrate | Provider sign-in, provider groups and linked accounts | `configuration-identity.md`, `remote-administration.md` |
| v0.17 Integrate | BACnet/SC and the signing batch; ACME for the listener | `certificates-and-keys.md`, `certificate-tooling.md` |
| After v0.12 | The BACnet/SC integration hub | `sc-integration-hub.md` |
