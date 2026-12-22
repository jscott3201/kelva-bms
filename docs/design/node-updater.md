# Kelva design note: the node updater (AIO-546)

Status: accepted by the owner on 2026-12-20, from the station and platform split pass (questions 10 to 12 of
[`node-lifecycle-security.md`](node-lifecycle-security.md), all as recommended). Design only: nothing here is built.
The build is AIO-571 (units, request channel and the limits act, v0.4 Serve) and AIO-546 (installs, windows,
return, restore and rollback, v0.12); the update path that uses it is AIO-271. Where this note and the lifecycle note differ on the
updater, this note wins. Amended by [`releases-and-channels.md`](releases-and-channels.md) (owner, 2026-12-20): the stage
acts (`stage` and `stage-assistant`) also walk the Sigstore TUF snapshot carried in each release file, by the TUF client
rules with version floors; each manifest names its `product`, which must match the inbox name it arrived under; the
release file's layout and bounds and the manifests' fields are defined there; checked trust material is copied to
`updater-out/trust/` for the node to read.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** Each release has a second
signed release file, `kelva-assistant-<version>`, with its own manifest and the same Sigstore identity, at the inbox's
fixed name `assistant-release`. The node fetches it only when the root-owned marker `/usr/lib/kelva/assistant.enabled`
exists, which the `kelva-assistant` package installs; an offline update file for such a box carries both. With the
marker, `stage` unpacks it into `builds/<version>/assistant/`, and a new act, `stage-assistant`, stages the assistant
release whose version equals the running build's into `builds/<current>/assistant/` (the first install; equality, not
newer). Preflight runs the assistant's check mode as `kelva-assistant` with its sandbox, no credentials and no network.
A missing or failed assistant build never blocks a switch: the node switches and the assistant stays stopped, parked
with reason `version`. Return and rollback move and restart both. Without the marker an assistant release is refused,
and once the marker goes the updater deletes `assistant/` from every kept build. The `limits` act also writes the
assistant unit's drop-in (its memory figures, its interface allow-list, its address deny list and the resolvers and
proxy allowed through it, in the request fields `assistant_memory_high_mib`, `assistant_memory_max_mib`,
`assistant_interfaces`, `assistant_deny` and `assistant_allow`, whose grammar and bounds that note gives), so the updater's
write access widens to that unit's drop-in directory. The assistant's state never enters `health.json`, the health
window, the return decision or restricted start.

## Summary

The node cannot install, switch to or return from its own builds: a build that crashed or hung cannot roll itself
back, the node's sandbox forbids writing installed code, and a node an attacker has taken must not be able to plant
code that outlives it. One small helper outside the node process does those acts. It is the only part of Kelva that
runs as root, and it is built so that it trusts nothing the node writes.

- `kelva-updater` is a package-owned binary with its own oneshot unit. It opens no listener, reaches no network, has
  no accounts, and holds no key: no TLS key, not the data key, not the node signing pair, not the ACME account key
  and not the site-link key.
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
| Restricted start after three unclean ends in 30 minutes, counted from the start log ([supervision note](supervision-recovery.md)) | The window and the count are kept apart (below) |
| No separate host administration listener or second set of accounts; host settings stay with the host (questions 11, 12) | The updater adds no way in and changes no host setting |

## What is installed where

| Path | Owner and mode | Holds | Written by |
| --- | --- | --- | --- |
| `/usr/lib/kelva/kelva-updater` | root, 0755 | The updater | The package manager only |
| `/usr/share/kelva/sigstore/trusted_root.json`, `root.json` | root, 0644 | The Sigstore trusted root and the Sigstore TUF root it was taken from; newer ones the updater has checked are kept in `updater/` and copied to `updater-out/trust/` | The package manager only |
| `/usr/lib/kelva/seed/` | root, 0755 | The release file of the build the package was made with | The package manager only |
| `/usr/bin/kelva`, `/usr/bin/kelva-node` | root | Links to the tools in `/var/lib/kelva/builds/current/`; the node unit starts `builds/current/kelva-node` | The package manager only |
| `/var/lib/kelva/` | root, 0755, not writable by `kelva` | The parent of everything below, so the node cannot rename away or replace `builds/`, `updater/` or `updater-out/` | The package |
| `/var/lib/kelva/builds/<version>/` | root, 0755; files 0644 or 0755 | One installed build per directory, two kept | The updater only |
| `/var/lib/kelva/builds/current`, `previous` | root | Links to the running and the previous build | The updater only |
| `/var/lib/kelva/updater/` | root, 0700 | The updater's state record, its lock, staged copies, preflight records, failed versions | The updater only |
| `/var/lib/kelva/updater-out/result.json` | root, 0644 in a 0755 directory | The result of the last request | The updater only |
| `/var/lib/kelva/updater-out/trust/` | root, 0755; files 0644 | A copy of the Sigstore trust material the updater last checked (TUF root and its version, targets version, trusted root), read by the node with a size bound; the updater never reads it back | The updater only |
| `/var/lib/kelva/updates/` | `kelva`, group `kelva`, 0750 | The inbox: `request`, and at fixed name the `release` file | The node |
| `/var/lib/kelva/store/` | `kelva`, 0700 | The live store, and beside it in the same directory `next/` (a converted copy), `pre-update/`, `failed-<version>/`, `displaced/`, `prepared/` (a restore's prepared store) and the mark `carry-over`; every rename stays inside this directory | The node, and `kelva` steps the updater starts |
| `/var/lib/kelva/history/db/` | `kelva`, 0700 | The history store's SQLite file, with the same `next/`, `pre-update/`, `failed-<version>/`, `displaced/` and `prepared/` beside it; sealed, late and catalog files sit outside `db/` and are never copied, converted or swapped (AIO-840) | The node, and `kelva` steps the updater starts |
| `/run/kelva/health.json` | `kelva`, group `kelva`, 0640 | The node's readiness, rewritten every 10 s | The node |
| `/run/kelva-updater/hold` | root, 0644 in a root 0755 directory, in memory | Present while a switch, restore or rollback has the node stopped; the node unit and its console socket unit carry `ConditionPathExists=!/run/kelva-updater/hold`, so nothing starts the node mid-swap | The updater only |
| `/var/lib/kelva/lifecycle/starts.log` | `kelva`, 0640 | The start log of the supervision note: one `end` per start | The node; its unit's `ExecStopPost=` only when the node wrote no end |

**Why builds are under `/var/lib`.** The package manager owns `/usr` and would not know these files, so builds that
arrive through the update path live in the node's state tree. The package installs only what changes rarely: the
updater, its units and the Sigstore trust material. Hosts that mount `/var` with `noexec` cannot run a build from there; the
package's install check refuses with that reason, and the install guide gives the bind mount that fixes it.

**Repairing the updater.** Because the updater is a package file, a broken updater is fixed by installing a newer
package with the package manager, which never goes through the updater. A Sigstore log rotation needs no package: the
stage act takes newer trust material from the TUF snapshot in the release file; only a snapshot that does not walk
from the packaged TUF root needs a newer package ([`releases-and-channels.md`](releases-and-channels.md)).
On install, the package asks the updater to install its seed build only when no build is installed yet; otherwise
the seed waits for a person to choose it as an ordinary update.

**The updater and the builds move apart.** The package-owned updater changes on the package manager's schedule, while
builds carry the manifest, `health.json`, the start log's events and the console protocol. Each signed manifest names
the lowest updater version that can install it, and the updater refuses a release that asks for a newer updater with
the reason "upgrade the package". The package's own files are the updater, its units, the Sigstore trusted root and TUF root, the seed and
the links in `/usr/bin`; builds are never the package manager's.

## Units and sandbox

- `kelva-updater.path` uses `PathChanged=` on `/var/lib/kelva/updates/request`, so a request left behind does not start
  the service again and again, and starts `kelva-updater.service`.
- `kelva-updater.service` is a oneshot run with a time bound per request (30 minutes). It does one act and exits; the
  health window is watched by a unit of its own. It runs as root with an **empty capability bounding set**: root's user id owns the build tree and is
  allowed by the service manager to stop and start units and to start transient units as `kelva`, and it needs no
  capability for either. `NoNewPrivileges`, `ProtectSystem=strict` with write access only to the builds, `updater`
  and `updater-out` directories and the node unit's drop-in directory, `InaccessiblePaths` for the store, history and keys (every step on the node store and the history SQLite file runs in a transient unit as `kelva`, never in the updater's own), `ReadOnlyPaths` for the bundles (to check a bundle's plain
  header), `PrivateNetwork`,
  address families limited to Unix sockets, the system-service call filter, and the supplementary groups `kelva`
  (to read the inbox) and `kelva-admin` (to reach the console socket).
- `kelva-updater-recover.service` runs once at boot, ordered before `kelva-node.service`, and on the failure of any
  updater unit (`OnFailure=`). It only finishes or undoes file steps that the state record shows in progress; it never
  starts the node and never waits on it, so it cannot hold up the node's start.
- `kelva-updater-window.service`, ordered after `kelva-node.service`, watches a health window, a return window or a
  restore window. The updater starts it after it starts the node, and `kelva-updater-recover` starts it at boot when
  the record shows a window open. It holds the lock for the window's length.
- The node unit restarts on failure only, so the clean exit of a stop for an update, a return, a restore or a rollback
  is never restarted by the service manager in the middle of a step; the updater starts the unit when its step is
  done.
- **Why root and not a user of its own.** A dedicated user would need service manager rules (polkit) to stop and
  start the node unit and to run steps as `kelva`, and those rules differ between distributions. Root with no
  capabilities gets the same with one standard setting. AIO-546 may revisit this if the rules turn out simple on the
  supported releases.

## The request

The node writes `request` with a write to a temporary name and a rename. It is one JSON object of at most 4 KiB:

| Field | Values |
| --- | --- |
| `id` | A ULID made by the node, used once |
| `act` | `stage`, `stage-assistant`, `preflight`, `switch`, `restore`, `rollback`, `cancel`, `limits` |
| `version` | Required for `preflight` and `switch`: a version matching `^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(-[a-z0-9.]{1,32})?$` |
| `accept_changed` | `switch` only: true when a person read a preflight that was not all "same" and chose to continue |
| `retry_failed` | `stage` only: true when a person chose to install a version that failed before |
| `limits` | `limits` only: whole numbers for `watchdog_sec`, `restart_sec`, `memory_high_mib` and `memory_max_mib`, each checked again by the updater against the bounds of the supervision note's settings (AIO-553); decided 2026-12-20, see "Limits" |

No field names a path, an argument or an environment variable. Unknown fields, duplicate keys and a reused `id` are
refused. A request that arrives while another run or a window holds the lock gets a `busy` result, written by the
request's own run of `kelva-updater.service`. The files an act uses have fixed names inside the inbox.

The updater opens every inbox file with `openat2` and `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS` from a handle on
the inbox directory, refuses anything that is not a regular file, and never changes the owner or mode of anything in
the inbox. It does not delete inbox files: it records the `id` of each request it handled, so a stale request that
triggers the path unit again is ignored, and the node removes old files.

**The result** is one JSON object of at most 16 KiB in `updater-out/result.json`: the request `id`, the act, done
or refused, a reason code and a short text. The node reads it with a size bound and a strict schema and shows the
text as untrusted text. A request with no result within its time bound raises a node alarm, and the updater's state
is a health point and its failures a node alarm (lifecycle note, health table, row "Updater").

## The acts

**Stage.** The updater copies `release` into its own directory while hashing it, then checks only that copy, under the
release file layout and bounds of [`releases-and-channels.md`](releases-and-channels.md): fixed members in a fixed order,
each within its bound, before anything is parsed. It walks the Sigstore TUF snapshot first, by the TUF client rules
(each root version N+1, signed by a threshold of the old and of its own keys; targets checked against the newest
root and refused below the kept targets version; the trusted root replaced only from a higher targets version),
keeps the result in `updater/` and copies it to `updater-out/trust/`; a snapshot that fails leaves the current trust
material in place, and a walk that succeeds is kept even if the release is then refused. Then it verifies the
manifest and its bundle against the trusted root the walk leaves, so a release logged in a new log shard verifies:
the manifest's `product` is `node` for `release` (`assistant` for `assistant-release`), its `channel` agrees with its
version's suffix, it lists a build for the box's architecture, the bundle carries a timestamp authority's
timestamp, and the identity is exact (the certificate's source ref is `refs/tags/v` and the manifest's version, the
source digest its commit, the numeric repository and owner identifiers the Kelva repository's, a GitHub-hosted
runner). Then: every manifest entry of kind `build` for the box's architecture present in the build exactly once
and nothing else, their hashes,
the version pattern, the version equal to the manifest's, newer than the running build, and not in its list of
failed versions unless the request carries `retry_failed`. Unpacking:

- Only regular files that the manifest lists as builds for the box's architecture, with the hash it gives. No links, devices, named pipes, set-user or
  set-group bits, absolute names or `..`. Modes become 0644, or 0755 where the manifest marks a file executable.
- At most 2,000 entries, 256 MiB a file, 512 MiB in all, and 120 seconds.
- Free space checked first: twice the unpacked size, plus the sizes of the node store and the history SQLite file for the preflight's copies, which are removed before the switch makes its own of the same size.
- Into `builds/.staging-<random>/`, synced, then renamed to `builds/<version>/`, so a half-unpacked build never has a
  version's name. The updater creates every file itself, as root, and never changes an owner.

**Preflight.** The updater starts the new build in check mode, as `kelva`, in a transient unit with the node's
sandbox, on copies of the store and of the history SQLite file the check makes for itself, so a broken conversion of either shows before the node stops. It captures the check's output into its own directory
and keeps a preflight record binding the release digest, the running build, the store's published head revision as
the check reported it, and the output's digest. The node shows that output to a person. The output also
lists what each built-in role gains and loses, against the role table that the running build left in the store. Any
difference in who may do what the running build can do counts as not "same", and so does a missing table
([`configuration-identity.md`](configuration-identity.md), "Built-in roles"). It names each flagged grant of an outside
party that could do more after the update, since only an owner administrator on site may accept that
([`remote-administration.md`](remote-administration.md), "An update is no way round this"). A `switch` is accepted only
against a preflight record of the same version less than 24 hours old, and, when the output was not all "same", only
with `accept_changed`. At the switch the convert step reports the head revision of the stopped store; if it differs
from the preflight record's, something was published since, the switch is abandoned before the swap, and the node
must run the preflight again. So nothing published after a preflight escapes its "not all same" rule. That check after the stop is a backstop:
from an accepted `switch` on, the node refuses to publish anything but an act that only lowers access (typed refusal "update in progress") until the switch ends
or is abandoned, and the updater compares the head revision in `health.json` with the preflight record's before it
asks the node to stop, abandoning with the node still running if it moved. So a publish costs no outage and no agent
drain, and cannot make a switch repeat.

**Switch.** In order, each step written to the state record first:

1. **Stop for update.** The updater writes `/run/kelva-updater/hold` (synced, recorded in its state record), then asks
   the node over the console socket to stop for an update. The hold keeps the console socket unit and the node unit
   from starting the node on a connection mid-swap; the updater removes it just before it starts a build in step 5, or
   when it abandons, and memory clears it at boot, before the recover unit runs. The node ends
   without releasing claims, writes its end line with the cause `update`, and exits. A stop signal (`SIGTERM`, as from `systemctl stop` or a host shutdown) is always a planned shutdown and
   releases claims, paced, as command authority says; the node never reads intent from a signal. Claims are kept only
   when the node ends the process itself after an in-band request: this console stop, or `node.restart` (supervision
   note). The updater waits out the stop budget
   (the unit's `TimeoutStopSec`, about 5 minutes with `EXTEND_TIMEOUT_USEC`). A node that does not stop in time is
   killed and the update is abandoned: the old build starts again on its untouched store.
   The time from this stop to the start in step 5 is bounded by the **stopped-time limit** (10 minutes by default; the
   figure is measured on the reference hardware under AIO-200). Equipment holds its last values meanwhile. If the
   bundle or the conversion is not done within it, the update is abandoned before the swap and the old build starts
   on its untouched store.
2. **Bundle.** A transient unit runs the old build as `kelva` to take a configuration bundle of the stopped store.
   The updater opens the bundle with the same `openat2` rule as the inbox (`RESOLVE_BENEATH`, `RESOLVE_NO_SYMLINKS`,
   regular files only), reads at most 64 KiB of its plain header and parses it with a strict, bounded parser. It checks
   that the header names this site, the old build and a digest that matches its
   encrypted part. The agent drain the node does before asking is a courtesy to agents: an agent claim it skipped is
   kept and checked at start-up like any other.
3. **Convert.** A transient unit runs the new build as `kelva` to convert a fresh copy of the stopped store and of the history SQLite file. The copy
   made at preflight was only the check: converting after the stop loses no record written while the node ran
   through the bundle and the drain. The new build refuses a jump it has no conversion chain for, and the switch
   stops there.
4. **Swap.** A transient unit as `kelva`, inside `store/` and then inside `history/db/`, renames each live file set to
   `pre-update/` and `next/` into place, then syncs each directory; a failure between the two puts the first back. The updater moves `previous` and `current` by renaming new links over them.
5. **Start** the node unit and start the window unit.

The updater itself never opens the store: every step on node data runs as `kelva`.

**The health window**, 15 minutes. The updater reads only local sources, each with a bound and a strict parse:

- the node unit's state from the service manager: active, ready (`Type=notify`), main process status, restarts;
- the start log, as hostile input: opened without following links, at most 512 lines of 512 bytes, each line checked
  against the fixed fields and events of the supervision note (`start`, `opened` with the store's start counter,
  `intent` for a planned restart, `end`, `cleared`); a line that fails is counted, and a log that fails as a whole
  counts as unhealthy;
- `/run/kelva/health.json`, at most 16 KiB with a fixed schema: store open, the node's own call to its API (`/healthz`) answered `ok` (three missed in a row, 10 s each, count as unhealthy),
  clock trusted, each driver network back to its pre-update link state, each deployment back to its state or the one
  requalification gave it, and the store's published head revision (read before a switch's stop). A file older than
  60 seconds counts as unhealthy.

The node reports its own readiness, so a node that lies can keep itself installed; it could do the same by behaving,
so the window protects against failure, not against a node already taken.

**Commit.** A healthy window is recorded, and the build two versions back is deleted. `previous` and `pre-update/` are
kept until the next update is staged, for a rollback.

**Return.** An unclean end, a readiness check missed past its grace, or a stale health file ends the window:

- If the new build is still running, the updater asks it over the console socket to stop for a return. The node
  releases, paced, every claim it placed since this start (its start counter), keeps the others, and exits.
- If it crashed or does not stop in time, it cannot release. Its store and history SQLite file are kept, read only, as `failed-<version>/` in each directory
  until the next committed update. The previous build's boot sweep finds the slots that hold a value at the node's
  levels with no claim in its ledger and lists them as orphans, as command authority does, with a High node alarm
  that names the failed build; orphans are never released by themselves.
- Occupant requests in the store that comes back all end at the previous build's first start, with their claims
  ([after-hours-requests.md](after-hours-requests.md), "A restore, a rollback or a return").
- The updater moves `current` back to `previous`, a `kelva` step swaps the pre-update copy back, the failed version
  joins the updater's list of failed versions, and the previous build starts. An unattended update window never
  stages a failed version again; a person may, with `retry_failed`.
- The returned build runs a **return window** of 15 minutes. It has nowhere further to return to: an unclean end in
  it counts toward restricted start (supervision note), and the updater stays out of the way.
- Audit and journal records of the failed window are exported from the failed store by a `kelva` step, and one record
  naming that file and its hash is appended to the restored chain (lifecycle note, step 10). The step also compares the
  access and the role tables of the two stores and carries over security notices not yet sent, as a rollback does.

A return and a rollback put an older copy of the store in place, so the `kelva` step gives its journal a new id, as a restore does: the older copy gives numbers a second time that a reader may have seen ([data-and-service-patterns.md](data-and-service-patterns.md)). Only the store that a restore displaced keeps its id.

A return, a restore or a rollback only ever activates `current`, `previous` or a newly checked newer build. No older
build is ever installed.

**Restore.** The running node, in setup or in service, receives the bundle and the recovery key at the console or on
the local page (a restore is local only), decrypts it, converts it and writes the prepared store to `store/prepared/`. Until then the bundle waits in `/var/lib/kelva/incoming/` ([api-agent-interface.md](api-agent-interface.md), “A file coming in”). On `restore`, the updater writes the hold as a switch does and asks the node to stop for a restore, which is a planned shutdown: claims
are released, paced, because the restored ledger replaces the running one. The node's `end` line says how many claims are left and how many of them it never tried to release ([supervision-recovery.md](supervision-recovery.md), "The start log"). The updater goes on only when the node wrote that line itself and the second number is 0. In every other case it abandons the restore before the swap, the node starts again on its own store, and the outcome says how many claims were not tried, so that a person releases them first and asks again. A rollback does the same. A `kelva` step keeps the displaced store
as `store/displaced/` for 7 days and at least until the next successful bundle, and moves the prepared store into place, and the
node starts with automation stopped, as the configuration note says. A restore opens a 15-minute window like an
update; a failure in it returns to the displaced store and the build that ran it.

**Remote access stays closed.** In an update, a restore, a return and a rollback the incoming store takes the state of
the remote access switch from the store it replaces ([remote-administration.md](remote-administration.md), "Site
settings"; AIO-915):

- A `kelva` step reads it once the node has stopped, and writes it into the incoming store **before** that store is
  moved into place. Every store made from a bundle is made with the switch closed. So the recover unit, which only moves
  files, can finish a swap after a power cut and never put an open switch where a closed one was.
- The build that wrote the replaced store reads it, since that store may have a newer layout than the incoming build
  knows. If even that build cannot read it, the switch is closed.
- A return that closes a switch for that reason raises a High node alarm that says so and names the console command that opens it,
  so that a person who ran the update from afar knows why they are out.
- A restore on a clean box starts with it closed ([configuration-identity.md](configuration-identity.md), "Restore").

**Ended access stays ended** (design lead, 2026-12-22, AIO-1065). A return, a rollback and a restore put an older store in
place, in which access is still live that somebody has ended since. So the same step carries the ends over, whoever
ended the access:

- What was disabled, ended, revoked or removed in the replaced store since is so in the incoming one, every ended group role
  included, and that the site is owner-held. An access window of the incoming store that is not open in the replaced one is
  ended.
- **Standing remote access for outside parties.** After a rollback the setting is off and no outside grant has the flag, as
  after a restore. After a return the setting is on, and a grant has its flag, only where both stores have it, and the
  earlier of the two ends holds.
- **One change.** The switch, the ends, the setting and the flags, the journal's new id and the notices are one transaction
  in the incoming store. What touches the `access` section is one revision, published by the service `node`, and its journal
  entry names the act and both builds. The step can run twice with the same result.
- **It holds nothing up.** A return and a rollback go on when the step fails. What a node does then is the next paragraph.

**The mark for the time between.** Until the step has written, the incoming store would open what was closed. So before the
updater writes `returning`, `restoring` or `rolling back` to its record, a `kelva` step puts a small file, `store/carry-over`,
beside the live store and syncs it and its directory. It names the act by an id that the record keeps from then on, both builds
and where the replaced store will be. The step that carries over takes it away as its last act, once its change is synced.
Where an earlier mark is still there, the store that is replaced now counts as closed itself, and the new mark says so.

- **A node that starts and finds the mark** has the step run first, 60 s at most: the build that wrote the replaced store
  reads it, as above, and the starting build writes. That is what happens after a power cut, since the recover unit only
  moves files.
- **When the step cannot be done** (the replaced store cannot be read, the disk is full, the mark itself is damaged), the node
  starts all the same. While the mark is there the switch counts as closed, standing remote access as off and every access
  window as ended, whatever the store says. A High node alarm says so and names the console command that opens the switch.
  Each later start tries again.
- **Opening the switch at the console** first writes that state into the store, with the setting off, the flags off and the
  windows ended, and then takes the mark away. So nothing comes back with it. When it cannot be written, the command is
  refused.
- The review at that start lists every live grant, token and window of an outside party, as after a restore on a clean box,
  because nobody can tell which of them had been ended.

**Ending access while an update is on its way** is never refused. An act that only lowers access ([settings-and-rights.md](settings-and-rights.md),
"Ending access") is published also after an accepted switch and in the health window, where nothing else is. Before the node
has stopped, the updater finds the moved head revision and abandons the switch. In the window the act stands, and a
return carries it over.

**Rollback.** After a committed update, a person may go back to the build before it while `previous` and
`pre-update/` are still kept (until the next update is staged). `rollback` takes no field: it activates `previous` with
the pre-update store and history SQLite file, which are already in that build's layout. Sealed files written since the
switch stay on disk and are listed in the displaced history file; the rollback screen says what span of history they hold.
The screen also lists what each built-in role gains and loses, from the role tables of the two stores, since a rollback gives back what the update took away, and the outside grants that lose their remote flag.
A sealed file's name carries the node version that sealed it, so two builds never write the same name, and a build
never overwrites or deletes a file its manifest does not list: the health condition names it until a person takes it in or removes it ([histories.md](histories.md), “Sealed files”). Hot samples of the failed window stay in the
displaced or failed history file, read only; they are not merged back. It writes the hold as a switch does. Like a restore it is local only, it stops the node as a
planned shutdown that releases claims, it keeps the displaced store and history SQLite file as `displaced/` in each directory, the node starts with
automation stopped, and it opens a window that returns to the displaced store on failure. The rolled-back version
joins the updater's list of failed versions, so an unattended update window never installs it again; a person may,
with `retry_failed`. Audit and journal records written since the update are exported from the displaced store by a
`kelva` step, and one record naming that file and its hash is appended to the rolled-back chain, as a return does.
That step also compares the access and the role tables of the two stores and carries over security notices not yet sent, as a restore
does ([`notifications-escalation.md`](notifications-escalation.md), "Security notices").
Everything else changed since the update (configuration published, settings, cases, access that was given) is lost from the running node
and stays only in the displaced store, as a restore loses what came after its bundle (configuration note). The
`rollback` act was added by the design lead on 2026-12-20, at the build lead's second review, to keep the promise of
going back; it falls within the owner's updater decision (lifecycle note, question 10) and adds no right: it is local
only, like a restore. Going back
further, or once `previous` is gone, is a restore of a bundle with the running build.

**Limits.** Decided by the owner on 2026-12-20 (lifecycle note, question 13): the updater also takes this duty, and its
units, request channel, lock, result and this act ship first, in v0.4 Serve (AIO-571), for the box settings of AIO-553;
the other acts follow in v0.12 (AIO-546). The node's box settings let a person change the figures of the node's own unit: the watchdog interval, the restart delay and the two memory limits (supervision note; AIO-553). They are changed under the right Administer node, and every change in their Supervision and resources group is an authority change ([the settings and rights note](settings-and-rights.md)); the node records the figures and the updater writes the drop-in. The node is sandboxed and cannot write its unit, so it records the wanted values and sends `limits`. The updater checks each against its bounds again, writes them as one drop-in, `/etc/systemd/system/kelva-node.service.d/50-settings.conf` (the only file it writes outside its own directories), asks the service manager to reload, and the values take effect at the node's next restart. This is the node's own unit, not a host setting: the hardware watchdog (`RuntimeWatchdogSec`) and everything else of the host stay with the host, and the node only shows them.

**Cancel** abandons a staged or preflighted update and deletes its build directory. It does nothing during a switch
or a window.

## Crash safety

The state record, `updater/state.json`, is written to a temporary file, synced, renamed and its directory synced
before every step. States, each meaning that step has started: idle, staged, preflighted, stopping, bundling, converting, swapping,
starting, window, committed, returning, return window, restoring, rolling back. Every step can run twice with the same result: a link
rename leaves either link whole, and a store or history step looks, in each directory, at which of the live, converted and pre-update files exist
before it moves one.

`kelva-updater-recover.service` reads the record at boot, before the node starts, and only moves files:

| Record says | Recovery does |
| --- | --- |
| idle, staged, preflighted, committed | Nothing, but for a mark as in the next paragraph |
| stopping, bundling, converting | The old build, its store and its history SQLite file are untouched: remove `next/` in each directory, record the update abandoned; the node starts as before |
| swapping, starting | Finish the swap in each directory and the links; the node starts as the new build and the window unit opens a full window |
| window | Nothing to move; the window unit reopens the window with what is left of it, at least 5 minutes |
| returning | Finish the links and the swap of the return in each directory. A mark stays for the node to find |
| return window, restoring, rolling back | Finish any file step; a mark stays for the node to find; the window unit reopens the window |

Recovery takes a mark `store/carry-over` away only when its id is not that of the last act that the record says has begun:
the power went between the two, and the live store is still the one that ran. Any other mark stays, also when the record
says idle or committed again, because the step it stands for has not been done.

One lock, `updater/lock`, is held by every run of the request, recovery and window units. A second request during a run or a window gets a
`busy` result. Two updates never run at once.

## The seam with restricted start

An unclean end inside the window belongs to the updater: it returns to the previous build, and that end does not
count toward restricted start. The count of three unclean ends in 30 minutes runs only on a committed build and
starts afresh after a return. An unclean end in the return window counts (supervision note, "Restarting the
process").

## Who may ask

Staging, preflight, switching and cancelling an update are the Administrator's "Restore and update" right with a
fresh sign-in, as for any update (configuration note). A restore and a rollback are local only (configuration note, case 35). Node
settings, interface roles, `recover` and `decommission` are at the console, as already decided. From a remote session, staging and applying an update need an owner administrator with a
fresh second factor, a restore and a rollback are refused, and a site setting may widen apply to outside Administrators inside an
access window ([remote-administration.md](remote-administration.md), AIO-560). The updater adds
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
