# Kelva design note: the node updater (AIO-546)

Status: accepted by the owner on 2026-12-20, from the station and platform split pass (questions 10 to 12 of
[`node-lifecycle-security.md`](node-lifecycle-security.md), all as recommended). Design only: nothing here is built.
The build is AIO-546; the update path that uses it is AIO-271. Where this note and the lifecycle note differ on the
updater, this note wins.

## Summary

The node cannot install, switch to or return from its own builds: a build that crashed or hung cannot roll itself
back, the node's sandbox forbids writing installed code, and a node an attacker has taken must not be able to plant
code that outlives it. One small helper outside the node process does those acts. It is the only part of Kelva that
runs as root, and it is built so that it trusts nothing the node writes.

- `kelva-updater` is a package-owned binary with its own oneshot unit. It opens no listener, reaches no network, has
  no accounts, and holds no TLS key and not the data key.
- It never reads or writes the node's data. Every step that touches the store runs as the `kelva` user, in a
  transient unit the updater starts and waits on.
- The node asks through one small request file with a fixed grammar that names no path. The updater keeps its own
  root-only record of what it has checked and done, and acts only on that record.
- Every step is recorded before it runs, so a power cut at any point resumes to a defined state.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| One binary for the node; drivers compiled in (owner, 2026-12-18) | The updater is a second binary of the package, not of the node. Nothing of the running node moves out of its process except the parser child (AIO-537) |
| Releases signed keylessly in CI; no older version installs (AIO-177, question 4) | The updater does the check that counts, on its own copy of the file |
| A failed update returns by itself only inside a 15-minute window (question 5) | The updater runs the window and the return |
| Planned restarts and updates keep claims; a planned shutdown releases them, paced (command authority) | The updater names the stop it asks for (below) |
| Restricted start after three unclean ends in 30 minutes, counted from the start log (supervision note) | The window and the count are kept apart (below) |
| No separate host administration listener or second set of accounts; host settings stay with the host (questions 11, 12) | The updater adds no way in and changes no host setting |

## What is installed where

| Path | Owner and mode | Holds | Written by |
| --- | --- | --- | --- |
| `/usr/lib/kelva/kelva-updater` | root, 0755 | The updater | The package manager only |
| `/usr/share/kelva/sigstore/trusted_root.json` | root, 0644 | The Sigstore trusted root | The package manager only |
| `/usr/lib/kelva/seed/` | root, 0755 | The release file of the build the package was made with | The package manager only |
| `/var/lib/kelva/builds/<version>/` | root, 0755; files 0644 or 0755 | One installed build per directory, two kept | The updater only |
| `/var/lib/kelva/builds/current`, `previous` | root | Links to the running and the previous build | The updater only |
| `/var/lib/kelva/updater/` | root, 0700 | The updater's state record, its lock, staged copies, preflight records, failed versions | The updater only |
| `/var/lib/kelva/updater-out/result.json` | root, 0644 in a 0755 directory | The result of the last request | The updater only |
| `/var/lib/kelva/updates/` | `kelva`, group `kelva`, 0750 | The inbox: `request`, and at fixed names the `release` file and the restore's prepared store | The node |
| `/run/kelva/health.json` | `kelva`, 0640 | The node's readiness, rewritten every 10 s | The node |
| `/var/lib/kelva/lifecycle/starts.log` | `kelva`, 0640 | The start log of the supervision note: one `end` per start | The node; its unit's `ExecStopPost=` only when the node wrote no end |

**Why builds are under `/var/lib`.** The package manager owns `/usr` and would not know these files, so builds that
arrive through the update path live in the node's state tree. The package installs only what changes rarely: the
updater, its units and the trusted root. Hosts that mount `/var` with `noexec` cannot run a build from there; the
package's install check refuses with that reason, and the install guide gives the bind mount that fixes it.

**Repairing the updater.** Because the updater and the trusted root are package files, a broken updater or a rotated
Sigstore root is fixed by installing a newer package with the package manager, which never goes through the updater.
On install, the package asks the updater to install its seed build only when no build is installed yet; otherwise
the seed waits for a person to choose it as an ordinary update.

## Units and sandbox

- `kelva-updater.path` watches `/var/lib/kelva/updates/request` and starts `kelva-updater.service`.
- `kelva-updater.service` is a oneshot run with a time bound per request (30 minutes, plus the health window for a
  switch). It runs as root with an **empty capability bounding set**: root's user id owns the build tree and is
  allowed by the service manager to stop and start units and to start transient units as `kelva`, and it needs no
  capability for either. `NoNewPrivileges`, `ProtectSystem=strict` with write access only to the builds, `updater`
  and `updater-out` directories and the node unit's drop-in directory, `InaccessiblePaths` for the store, history, keys and bundles, `PrivateNetwork`,
  address families limited to Unix sockets, the system-service call filter, and the supplementary groups `kelva`
  (to read the inbox) and `kelva-admin` (to reach the console socket).
- `kelva-updater-resume.service` runs the same binary once at boot, before `kelva-node.service`, and on the
  updater's failure (`OnFailure=`). It finishes whatever the state record says was in progress.
- **Why root and not a user of its own.** A dedicated user would need service manager rules (polkit) to stop and
  start the node unit and to run steps as `kelva`, and those rules differ between distributions. Root with no
  capabilities gets the same with one standard setting. AIO-546 may revisit this if the rules turn out simple on the
  supported releases.

## The request

The node writes `request` with a write to a temporary name and a rename. It is one JSON object of at most 4 KiB:

| Field | Values |
| --- | --- |
| `id` | A ULID made by the node, used once |
| `act` | `stage`, `preflight`, `switch`, `restore`, `cancel`, `limits` |
| `version` | Required for `preflight` and `switch`: a version matching `^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(-[a-z0-9.]{1,32})?$` |
| `accept_changed` | `switch` only: true when a person read a preflight that was not all "same" and chose to continue |
| `retry_failed` | `stage` only: true when a person chose to install a version that failed before |
| `limits` | `limits` only: whole numbers for `watchdog_sec`, `restart_sec`, `memory_high_mib` and `memory_max_mib`, each checked again by the updater against the bounds of the node settings note (AIO-548) |

No field names a path, an argument or an environment variable. Unknown fields, duplicate keys, a second request
while one runs, and a reused `id` are refused. The files an act uses have fixed names inside the inbox.

The updater opens every inbox file with `openat2` and `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS` from a handle on
the inbox directory, refuses anything that is not a regular file, and never changes the owner or mode of anything in
the inbox. It does not delete inbox files: it records the `id` of each request it handled, so a stale request that
triggers the path unit again is ignored, and the node removes old files.

**The result** is one JSON object of at most 16 KiB in `updater-out/result.json`: the request `id`, the act, done
or refused, a reason code and a short text. The node reads it with a size bound and a strict schema and shows the
text as untrusted text. A request with no result within its time bound raises a node alarm, and the updater's state
is a health point (lifecycle note, health table).

## The acts

**Stage.** The updater copies `release` into its own directory while hashing it, then checks only that copy: the
Sigstore bundle against the packaged trusted root and the release workflow's identity, the manifest's file hashes,
the version pattern, the version equal to the manifest's, newer than the running build, and not in its list of
failed versions unless the request carries `retry_failed`. Unpacking:

- Only regular files that the manifest lists, with the hash it gives. No links, devices, named pipes, set-user or
  set-group bits, absolute names or `..`. Modes become 0644, or 0755 where the manifest marks a file executable.
- At most 2,000 entries, 256 MiB a file, 512 MiB in all, and 120 seconds.
- Free space checked first: twice the unpacked size, plus the store's size for the copy the switch will make.
- Into `builds/.staging-<random>/`, synced, then renamed to `builds/<version>/`, so a half-unpacked build never has a
  version's name. The updater creates every file itself, as root, and never changes an owner.

**Preflight.** The updater starts the new build in check mode, as `kelva`, in a transient unit with the node's
sandbox, on a copy of the store the check makes for itself. It captures the check's output into its own directory
and keeps a preflight record binding the release digest, the running build and the output's digest. The node shows
that output to a person. A `switch` is accepted only against a preflight record of the same version less than 24
hours old, and, when the output was not all "same", only with `accept_changed`.

**Switch.** In order, each step written to the state record first:

1. **Stop for update.** The updater asks the node over the console socket to stop for an update. The node ends
   without releasing claims, writes its end line with the cause `update`, and exits. A stop signal (`SIGTERM`, as from `systemctl stop` or a host shutdown) is always a planned shutdown and
   releases claims, paced, as command authority says; the node never reads intent from a signal. Claims are kept only
   when the node ends the process itself after an in-band request: this console stop, or `node.restart` (supervision
   note). The updater waits out the stop budget
   (the unit's `TimeoutStopSec`, about 5 minutes with `EXTEND_TIMEOUT_USEC`). A node that does not stop in time is
   killed and the update is abandoned: the old build starts again on its untouched store.
2. **Bundle.** A transient unit runs the old build as `kelva` to take a configuration bundle of the stopped store.
   The updater checks that the bundle's plain header names this site, the old build and a digest that matches its
   encrypted part. The agent drain the node does before asking is a courtesy to agents: an agent claim it skipped is
   kept and checked at start-up like any other.
3. **Convert.** A transient unit runs the new build as `kelva` to convert a fresh copy of the stopped store. The copy
   made at preflight was only the check: converting after the stop loses no record written while the node ran
   through the bundle and the drain. The new build refuses a jump it has no conversion chain for, and the switch
   stops there.
4. **Swap.** A transient unit as `kelva` renames the live store to the pre-update copy and the converted copy into
   place, then syncs the directory. The updater moves `previous` and `current` by renaming new links over them.
5. **Start** the node unit and open the health window.

The updater itself never opens the store: every step on node data runs as `kelva`.

**The health window**, 15 minutes. The updater reads only local sources, each with a bound and a strict parse:

- the node unit's state from the service manager: active, ready (`Type=notify`), main process status, restarts;
- the start log, as hostile input: opened without following links, at most 512 lines of 512 bytes, each line checked
  against the fixed fields and events of the supervision note (`start`, `opened` with the store's start counter,
  `intent` for a planned restart, `end`, `cleared`); a line that fails is counted, and a log that fails as a whole
  counts as unhealthy;
- `/run/kelva/health.json`, at most 16 KiB with a fixed schema: store open, the node's own call to its API answered,
  clock trusted, each driver network back to its pre-update link state, each deployment back to its state or the one
  requalification gave it. A file older than 60 seconds counts as unhealthy.

The node reports its own readiness, so a node that lies can keep itself installed; it could do the same by behaving,
so the window protects against failure, not against a node already taken.

**Commit.** A healthy window is recorded, and the build two versions back is deleted.

**Return.** An unclean end, a readiness check missed past its grace, or a stale health file ends the window:

- If the new build is still running, the updater asks it over the console socket to stop for a return. The node
  releases, paced, every claim it placed since this start (its start counter), keeps the others, and exits.
- If it crashed or does not stop in time, it cannot release. Its store is kept, read only, as `store.failed-<version>`
  until the next committed update. The previous build's boot sweep finds the slots that hold a value at the node's
  levels with no claim in its ledger and lists them as orphans, as command authority does, with a High node alarm
  that names the failed build; orphans are never released by themselves.
- The updater moves `current` back to `previous`, a `kelva` step swaps the pre-update copy back, the failed version
  joins the updater's list of failed versions, and the previous build starts. An unattended update window never
  stages a failed version again; a person may, with `retry_failed`.
- The returned build runs a **return window** of 15 minutes. It has nowhere further to return to: an unclean end in
  it counts toward restricted start (supervision note), and the updater stays out of the way.
- Audit and journal records of the failed window are exported from the failed store by a `kelva` step, and one record
  naming that file and its hash is appended to the restored chain (lifecycle note, step 10).

A return or a restore only ever activates `previous` or a newly checked newer build. No older build is ever
installed: going back after the window means restoring the pre-update bundle while `previous` is still installed.

**Restore.** The running node, in setup or in service, receives the bundle and the recovery key at the console or on
the local page (a restore is local only), decrypts it, converts it and writes the prepared store at its fixed inbox
name, as today. On `restore`, the updater asks the node to stop for a restore, which is a planned shutdown: claims
are released, paced, because the restored ledger replaces the running one. A `kelva` step keeps the displaced store
as `store.displaced` (until the next successful bundle, or 7 days) and moves the prepared store into place, and the
node starts with automation stopped, as the configuration note says. A restore opens a 15-minute window like an
update; a failure in it returns to the displaced store and the build that ran it.

**Limits.** The node's settings let a person change the figures of the node's own unit: the watchdog interval, the restart delay and the two memory limits (supervision note; AIO-548). The node is sandboxed and cannot write its unit, so it records the wanted values and sends `limits`. The updater checks each against its bounds again, writes them as one drop-in, `/etc/systemd/system/kelva-node.service.d/50-settings.conf` (the only file it writes outside its own directories), asks the service manager to reload, and the values take effect at the node's next restart. This is the node's own unit, not a host setting: the hardware watchdog (`RuntimeWatchdogSec`) and everything else of the host stay with the host, and the node only shows them.

**Cancel** abandons a staged or preflighted update and deletes its build directory. It does nothing during a switch
or a window.

## Crash safety

The state record, `updater/state.json`, is written to a temporary file, synced, renamed and its directory synced
before every step. States: idle, staged, preflighted, stopping, bundled, converted, swapped, started, window,
committed, returning, returned, return window, restoring. Every step can run twice with the same result: a link
rename leaves either link whole, and a store step looks at which of the live, converted and pre-update files exist
before it moves one.

`kelva-updater-resume.service` reads the record at boot, before the node starts:

| Record says | Resume does |
| --- | --- |
| idle, staged, preflighted, committed, returned | Nothing |
| stopping, bundled, converted | The old build and its store are untouched: start the node as before and record the update abandoned |
| swapped, started | Finish the swap, start the new build, open a full window |
| window | Reopen the window with what is left of it, at least 5 minutes |
| returning | Finish the return |
| return window, restoring | Finish the step, then reopen the window |

One lock, `updater/lock`, is held by every run of either unit. A second request during a run or a window gets a
`busy` result. Two updates never run at once.

## The seam with restricted start

An unclean end inside the window belongs to the updater: it returns to the previous build, and that end does not
count toward restricted start. The count of three unclean ends in 30 minutes runs only on a committed build and
starts afresh after a return. An unclean end in the return window counts (supervision note, "Restarting the
process").

## Who may ask

Staging, preflight, switching and cancelling an update are the Administrator's "Restore and update" right with a
fresh sign-in, as for any update (configuration note). A restore is local only (configuration note, case 35). Node
settings, interface roles, `recover` and `decommission` are at the console, as already decided. The updater adds
no way in of its own: it has no listener, and the request file is written only by the node.

## What this asks of others

Nothing of the engine, library or ontology. The stacks are not involved.

## Options rejected

| Option | Why not |
| --- | --- |
| The node installs, switches and returns by itself | A crashed build cannot roll itself back; its sandbox forbids the writes; a taken node could plant code |
| The updater inside each build, the old build's copy deciding | Repairing a broken updater would need a working updater; the package-owned updater is fixed by the package manager |
| The updater reading and writing the store as root | Root would parse node data; every step on node data runs as `kelva` instead |
| A request naming files or arguments | A confused deputy: the node could aim root at any file |
| Converting the store at preflight and switching to that copy | Records written during the bundle and the drain would be lost |
| systemd's own versioned-directory updater (`systemd-sysupdate`) | Checks GPG-signed checksum lists, not Sigstore, and has no window or return; its layout is reused |
| A dedicated user for the updater | Needs service manager rules that differ between distributions; may be revisited in AIO-546 |

## Sources, and what was not checked

- `sysupdate.d(5)` (systemd): directory targets, a current link and a kept count. Read 2026-12-20.
- `openat2(2)`: `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS`, Linux 5.6 and later; the supported Debian stable and
  Ubuntu LTS kernels are newer. Not checked on the reference hardware (AIO-21).
- Whether the service manager lets root with an empty capability bounding set start transient units as another
  user was not tried; AIO-546 checks it first.
