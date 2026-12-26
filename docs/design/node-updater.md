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
| One binary for the node; drivers compiled in (owner, 2026-12-18) | The updater is a second binary of the package, not of the node. Nothing of the running node moves out of its process except the parser child (AIO-537) and, if a loader ships, driver plugin runners ([driver-plugins.md](driver-plugins.md)) |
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
| `/var/lib/kelva/store/` | `kelva`, 0700 | The live store, and beside it in the same directory `next/` (a converted copy), `pre-update/`, `failed-<version>/`, `displaced/` and `prepared/` (a restore's prepared store), and the carry-over file with its spare and the ends that one build writes for the other ("The carry-over file"); every rename stays inside this directory | The node, and `kelva` steps the updater starts |
| `/var/lib/kelva/history/db/` | `kelva`, 0700 | The history store's SQLite file, with the same `next/`, `pre-update/`, `failed-<version>/`, `displaced/` and `prepared/` beside it; sealed, late and catalog files sit outside `db/` and are never copied, converted or swapped (AIO-840) | The node, and `kelva` steps the updater starts |
| `/run/kelva/health.json` | `kelva`, group `kelva`, 0640 | The node's readiness and the state of both stop switches, rewritten every 10 s and at once when a switch changes | The node |
| `/var/lib/kelva/updater-out/hold` | root, 0644 in a 0755 directory, on the disk | Present while a switch, return, restore or rollback has the node stopped, and while recovery moves files; the node unit and its console socket unit carry `ConditionPathExists=!/var/lib/kelva/updater-out/hold`, so nothing starts the node mid-swap, after a power cut neither. It is made at install as `hold-spare` and only renamed, so a full disk stops nobody from writing it or taking it away; each rename is synced | The updater only |
| `/run/kelva-updater/window.json` | root, 0644 in a root 0755 directory, in memory | Present while a window is open: tells the node which one and until when (“The health window”) | The updater only |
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
  updater unit (`OnFailure=`). It only finishes or undoes file steps that the state record shows in progress, and writes the window's file again.
  Before it moves the first file it writes the hold if it is not there, at a boot too, and takes it away when the last one is moved.
  The hold is on the disk, so a power cut leaves it. So when the recover unit dies at any moment, its first one at a boot included, the
  node does not start on stores that are half moved: the next run finishes the step and starts the node, because a start is owed. When it
  gets through at a boot, the service manager starts the node as always. Like every unit of the updater that touches the node's folders, it has the node unit's
  `RequiresMountsFor=/var/lib/kelva/store` (AIO-571, not tried yet): without the disk it would find neither the record nor the
  hold, and do nothing. After a failure it does more (“When the updater itself fails”). It never waits on the node's start, so it cannot hold it up.
- `kelva-updater-window.service`, ordered after `kelva-node.service`, watches a health window, a return window or a
  restore window. The updater starts it after it starts the node, and `kelva-updater-recover` starts it at boot when
  the record shows a window open. It holds the lock for the window's length, but not while it waits for a node that a person has stopped (“Crash safety”). It also starts while a carry-over file is
  there, a `kelva` step says whether one is, and then has the ends read for the node ("The carry-over file").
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
from an accepted `switch` on, the node refuses to publish (typed refusal "update in progress"; an act that only lowers
access and the undoing of an unconfirmed reachability change are let through, "Ending access while an update is on its way") until the switch ends or is abandoned, and the updater compares the head revision in `health.json` with the preflight record's before it
asks the node to stop, abandoning with the node still running if it moved. So a publish costs no outage and no agent
drain. Only an end of access that is made between that look and the stop is found after it, by the convert step, and
costs one.

**Not while a change waits for its confirmation.** The node refuses the preflight, a switch and a rollback that a person
asks for (`update_change_waits`) until the reachability change is confirmed or undone, and says how long that takes, which
is usually about 10 minutes. A person who is in a hurry confirms it or undoes it at once. It is not refused when
damage of the store keeps the undo out, since the repair can come with an update. A return by itself in the health window
is never refused for this.

**Switch.** In order, each step written to the state record first:

1. **Stop for update.** The updater writes `/var/lib/kelva/updater-out/hold` (synced, recorded in its state record), then asks
   the node over the console socket to stop for an update. The hold keeps the console socket unit and the node unit
   from starting the node on a connection mid-swap; the updater removes it just before it starts a build in step 5, or
   when it abandons. After a power cut the recover unit takes it away. The node ends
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
   through the bundle and the drain. The step gives the updater the number of the last start in the stopped store, and
   the state record keeps it for a return. The new build refuses a jump it has no conversion chain for, and the switch
   stops there.
4. **Swap.** A transient unit as `kelva` makes the spare carry-over file first, and the update is abandoned when it cannot. Then, inside `store/` and then inside `history/db/`, it renames each live file set to
   `pre-update/` and `next/` into place, then syncs each directory; a failure between the two puts the first back ("Crash safety" has the
   order of the files). The updater moves `previous` and `current` by renaming new links over them.
5. **Start** the node unit and start the window unit.

The updater itself never opens the store: every step on node data runs as `kelva`.

**The health window**, 15 minutes. The updater reads only local sources, each with a bound and a strict parse:

- the node unit's state from the service manager: active, ready (`Type=notify`), main process status, restarts;
- the start log, as hostile input: opened without following links, at most 512 lines of 512 bytes, each line checked
  against the fixed fields and events of the supervision note (`start`, `opened` with the store's start counter,
  `intent` for a planned restart, `end`, `cleared`); a line that fails is counted, and a log that fails as a whole
  counts as unhealthy;
- `/run/kelva/health.json`, at most 16 KiB with a fixed schema: store open, the node's own call to its API (`/healthz`) answered `ok` (three missed in a row, 10 s each, count as unhealthy; a node that opens no listener on purpose, because no interface has the management role, says that instead, and it counts as healthy),
  clock trusted, the state of both stop switches (written at once when one changes), each driver network back to its pre-update link state, each deployment back to its state or the one
  requalification gave it, and the store's published head revision (read before a switch's stop). A file older than
  60 seconds counts as unhealthy.

**While the store waits for a person** (design lead, 2026-12-26, AIO-1275; [configuration-identity.md](configuration-identity.md),
“A store that starts in another box”), `health.json` says so, and the window stands still. That is neither healthy nor unhealthy: going
back would only wait again, and a build that has never been allowed to command has shown nothing yet. The updater keeps `window.json` open
meanwhile, and `previous` and `pre-update/` stay. When the wait has ended, the window goes on with what is left, 5 minutes at least.

**How the node knows of a window** (design lead, 2026-12-25, AIO-546). The updater writes `/run/kelva-updater/window.json` before it
takes the hold away and starts a build, and the window unit writes it again when it opens the window. It has the kind (`health`, `return`,
`restore` or `rollback`), the version of the build that is watched, the id of the boot, and the end of the window on the boot clock in
seconds. The updater takes it away at a commit, and in a return only when the hold is in place, so no start falls between the two. After a reboot the directory is empty, so
`kelva-updater-recover` writes the file before the node starts, whenever it leaves the record with a window open or about to open.

The node reads at most 4 KiB with a strict parser. A window is open for it when the version and the boot are its own and the end has not
come, so a file that a dead updater left behind ends by itself. Two things ask for it, both for the kind `health` only:

- **Publishing is paused** while it is open, but for the closed list below. A file that is there and cannot be read counts as open.
- **A start that is refused releases nothing** while it is open ([supervision-recovery.md](supervision-recovery.md), “Loops that never
  reach the sweep”). A file that cannot be read counts as none, because a value that stays on equipment with nobody behind it is worse
  than a release too many.

The node reports its own readiness, so a node that lies can keep itself installed; it could do the same by behaving,
so the window protects against failure, not against a node already taken.

**Commit.** A healthy window is recorded, and the build two versions back is deleted. `previous` and `pre-update/` are
kept until the next update is staged, for a rollback.

**Return.** An end that is neither a planned restart nor a person's stop (“When the updater itself fails”), a readiness check missed past its grace, or a stale health file ends the window. The
updater writes the hold first, so that the service manager does not start the failed build again in the middle of it:

- If the new build is still running, the updater asks it over the console socket to stop for a return. The node
  releases, paced, every claim whose value was sent since the switch, keeps the others, and exits. A schedule and a sequence keep one
  claim and change its value, so the number of a claim does not tell. The ledger therefore keeps, for each claim, the start of the node in
  which its value was last sent or its end was decided. The request names the last start of the store that comes back, from the state record, and the node
  releases every claim whose value was sent in a later one, however often the new build was started.
- In the window of a restore or a rollback the request asks for every claim. The two stores count their starts apart there, and the stop
  before the act has released, or tried to release, all that the store that comes back holds.
- If it crashed or does not stop in time, it cannot release. One that does not stop in time is ended before the swap. Its store and history
  SQLite file are kept, read only, as `failed-<version>/` in each directory until the next committed update.
- **What it left on the equipment is released by the build that comes back,** as the stop would have done ("The claims of the replaced
  store").
- Occupant requests in the store that comes back all end at the previous build's first start, with their claims
  ([after-hours-requests.md](after-hours-requests.md), "A restore, a rollback or a return").
- The updater moves `current` back to `previous`, a `kelva` step swaps the pre-update copy back, the failed version
  joins the updater's list of failed versions, and the previous build starts. An unattended update window never
  stages a failed version again; a person may, with `retry_failed`.
- The returned build runs a **return window** of 15 minutes. It has nowhere further to return to: an unclean end in
  it counts toward restricted start, but for one that a frozen service caused (supervision note), and the updater stays out of the way.
- Audit and journal records of the failed window are exported from the failed store by a `kelva` step, and one record
  naming that file and its hash is appended to the restored chain (lifecycle note, step 10). The step also compares the
  access and the role tables of the two stores and carries over security notices not yet sent, as a rollback does.

A return and a rollback put an older copy of the store in place, so the `kelva` step gives its journal a new id, as a restore does: the older copy gives numbers a second time that a reader may have seen ([data-and-service-patterns.md](data-and-service-patterns.md)). Only a store that a restore or a rollback displaced keeps its id when it comes back, because the one that replaced it had its own.

A return, a restore or a rollback only ever activates `current`, `previous` or a newly checked newer build. No older
build is ever installed. The one exception is a site of v0.5.2 that goes back from v0.12, which a person does by hand
and not the updater ([configuration-identity.md](configuration-identity.md), “When store conversions begin”; AIO-1167).

**The claims of the replaced store** (design lead, 2026-12-26, AIO-546). The ledger that comes back is older. It does not know a value
that the replaced build has sent, and it still has a claim that a person has released since. After a crash the slot can hold such a value,
and also after an orderly stop when a device did not answer. So the step that writes the ends also writes a list of claims, after every
return, restore and rollback, and the store that comes in takes it over.

- **What is on it.** After a return from an update: each claim whose value was sent, or that was ended, since the switch. After a return
  from a restore or a rollback: each claim that is open or ending, and each that was ended since that act. The ledger keeps for each claim the
  start in which its value was last sent or its end was decided, and the updater's record keeps the number of the last start of the store
  that went in. After a restore or a rollback that a person asked for: each claim that the stop has left open or ending.
- **What each entry has:** the claim, its point and level, its slot and place on the device, every value that it may have left there (sent,
  reported by the device, and those before until the new one was seen), its end where it has one, and whether it is over. On a virtual
  array the values are those that the node may have left on the device. It also has all that a row of the ledger must have (who made the
  claim, why, when, its unit), but not its request key, and what the driver needs to reach the device: after a restore the site can be
  another one, without that point.
- **What the ledger does with it,** in one transaction before the first look at any device. The entries that are over come first. Where the
  ledger has that claim open, it ends that one; elsewhere such an entry is left out. Then each other entry comes in as a claim that is
  ending, with its own id and a new number in this ledger.
  - **One claim in a slot is ending: the one that comes in,** and it has the values of both. The ledger's own open claim in the slot is
    over at once, as replaced, or for the cause that its end already had. Its values go along, because the act may have come before a device
    answered its release, and then its value is still there.
  - When the ledger has the same claim open, its row becomes the one that is ending, with both sets of values.
  - When it has the same claim as over, that row stays as it is, since it says who ended the claim and when. The entry gets a new id and
    names the old one.
- **The release** goes through command authority as any other: paced, after a read, and only where the slot still holds one of these values.
  It goes on while automation is stopped. The node takes no value for its own and puts none in force. A schedule or a sequence then claims
  again by the rules it has. A High node alarm names the failed build and lists what was released and what could not be, a device that the
  site does not have any more included.
- **A list that comes late** ("The carry-over file") skips a slot with a claim that was made since the return, and takes away the contested
  mark, or the place on the list for a person, that it explains.
- **It has a file and a bound of its own,** at most 20,000 claims and 40 MiB, in the older of the two builds' layouts and with the mode and the life of
  the file with the ends. When it is missing, cannot be read or is too long, access stays as it is. The High node alarm then says that a value
  of the failed build may stay on the equipment and that a command which a person has released may be in force again, and names the
  window's times.
- **What stays for a person.** A device may round a value, and the build may crash before it has read it back. Then nobody can tell that value
  from another writer's, and the slot is listed. So is every value in the node's levels whose origin nobody knows. An orphan is
  never released by itself, as command authority says.
- **After a restore that stays,** a schedule's claim that a person has ended since the bundle was made is open again, as all else in an
  older store is. Automation is stopped then, and a person starts it.

**Restore.** The running node, in setup or in service, receives the bundle and the recovery key at the console or on
the local page (a restore is local only), decrypts it, converts it and writes the prepared store to `store/prepared/`. Until then the bundle waits in `/var/lib/kelva/incoming/` ([api-agent-interface.md](api-agent-interface.md), “A file coming in”). On `restore`, the updater writes the hold as a switch does and asks the node to stop for a restore, which is a planned shutdown: claims
are released, paced, because the restored ledger replaces the running one. The node's `end` line says how many claims are left and how many of them it never tried to release ([supervision-recovery.md](supervision-recovery.md), "The start log"). The updater goes on only when the node wrote that line itself and the second number is 0. In every other case it abandons the restore before the swap, the node starts again on its own store, and the outcome says how many claims were not tried, so that a person releases them first and asks again. A rollback does the same. A `kelva` step keeps the displaced store
as `store/displaced/` for 7 days and at least until the next successful bundle, but a second restore or rollback in that time takes its place, and the screen says so before the act. The step moves the prepared store into place, and the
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
- With the site link, the same step carries over the relay operator's key, the newest relay list with its counter, and
  whether the pairing was ended and by whom ([site-link.md](site-link.md), "The relay list"). An end by a restore
  itself is not carried back when that restore fails. Going back to v0.12, which has no table for this, nothing is
  written; the pairing counts as ended and its private key is deleted. A pairing that is newer than the incoming store is
  treated the same, with a High node alarm. While a carry-over file is there, the node dials no relay.

**A tripped stop switch stays tripped** (design lead, 2026-12-22, AIO-1093). A person may stop automation in the health
window because the new version does something wrong, and the store that a return puts back is from before that. So the
same step carries over both stop switches ([command-authority.md](command-authority.md), "The stop switches") before the
swap, with who tripped each and when:

- **What counts.** A switch is tripped when the incoming store, the replaced store as far as its row can be read, or
  `health.json` says so. Where neither the row nor the file can be read, it counts as tripped. A file from an earlier boot
  counts as one that cannot be read.
- **The file.** A trip is written to the file before the person gets the answer, a reset only after the store has it. If
  the file cannot be written, it is removed. A start that has not read the switches from its store leaves what the file
  says. The same file keeps such a trip through an ordinary crash (AIO-1094).
- **The step may come late.** The carry-over file holds the state of both switches as the step found it after the stop. A
  restore or a rollback fills it in then, at the same length, before the file gets its name. The late step uses only the
  replaced store and this file, never `health.json`. For the spare and a damaged file the name decides for automation, and
  Stop agents counts as tripped ("The carry-over file").
- **The start on the older store.** Its ledger may have live claims that the trip had released, and it may have one-off
  changes and proposals of agents that the trip had taken away. The start does everything the trip does, before anything
  else writes. While only a carry-over file says that agents are stopped, they are refused, their claims are released and
  their one-off changes do not run, but nothing is removed or withdrawn until the step has said whether the switch was
  tripped.
- **An update's own stop.** The stop of agents that an update makes for itself is not carried over, and `health.json`
  tells the two apart. After a rollback or a restore whose window fails, automation stays stopped until an Administrator
  resets it, because nobody can tell whether somebody relies on the stop. The screen says so before the act.

**Ended access stays ended** (design lead, 2026-12-22, AIO-1065). A return, a rollback and a restore put an older store
in place, in which access is live that somebody has ended since. So the ends are carried over, whoever made them. The
**replaced store** is the one that ran last, the **incoming store** the one that takes its place. A clean box has no
replaced store, so nothing of this holds there ([configuration-identity.md](configuration-identity.md), "Restore").

- **Two halves.** The build that wrote the replaced store reads it, as for the switch above, and writes what was ended
  into a file. The incoming build puts that into the incoming store in one transaction. Each half is a `kelva` command
  in a transient unit, 60 s at most for both, so the updater still never reads the node's data. Of the other store the
  step reads only the numbers and hashes of `base_journal`, which no change of the layout touches.
- **What counts as ended since.** The step looks for the last journal entry that both stores have, by number and hash.
  No clock decides.
  - An end counts when it was made after that entry and still holds in the replaced store. What a closed state (below)
    took away is no end.
  - In the `access` section, and in the allow list of the `command` section, a row is ended when a revision after that
    entry took it out, as the removal of a provider does with its rows: the section at that entry is compared with the head. An act that still waits for its revision
    counts as well (AIO-1091). The step reads the waiting rows by themselves, so it has them also when the section is
    damaged, which is when acts wait longest. A row that was not there at that entry is
    no end, and neither is a person who is only missing. So somebody who was made after a bundle keeps their access when
    the node returns to the displaced store.
- **What is carried over:**
  - a person, agent, application or service that was disabled or removed, a token that was revoked, a window that was
    ended, one person's group role that was ended;
  - for each grant, group row and role that was changed since, the narrower of the two, or what both allow where neither
    is narrower, and the earlier end, also one that was brought forward and has not come yet;
  - each point that was taken off the allow list, and the closing of points to agents: a point stays open only where
    both stores have the same opening, and where the replaced store cannot be read every point is closed
    ([command-authority.md](command-authority.md), "Points that agents keep off"). Nothing else of the `command` section
    is carried over;
  - a remote flag that was taken off, for staff too, and the mark as an outside party;
  - that the site is owner-held;
  - who made each end and when, with the ids of the grants and group rows that were taken out, because who may give the
    access back depends on it
    ([settings-and-rights.md](settings-and-rights.md), "Ending access");
  - a password or second factor that was set since, in the form that both builds know. Where the incoming build cannot
    take one, the old one stops working and the person sets it anew. Every session ends;
  - each proof of an account that was removed, ended or used up since, by its number on the account: a passkey that
    somebody took off, what a reset ended, a recovery code that was used. New proofs there take numbers above the
    highest that either store has given that account;
  - a reset that still waits for its invite code: what it ended stays ended. The code itself is void, like every open
    invite code and every open permission for a first passkey, and an Administrator makes a new one
    ([configuration-identity.md](configuration-identity.md), "Invite codes").
- **Standing remote access for outside parties** is off after a rollback and a restore, and no outside grant has the
  flag. After a return the setting is on, and a grant has its flag, only where both stores have it. A restore turned
  both off, so the return to a displaced store leaves them off, and an owner administrator turns them on again.
- **One transaction** holds the ends, these settings, the remote access switch, the journal's new id where one is due,
  both stop switches, the notice of the kind Restore and the id of the act. A step that finds the act's id there does
  nothing. What touches the `access` section and the allow list is one revision by the service `node`, and its journal entry names the act
  and both builds.
- **When the node already runs on the incoming store** (below), three things differ:
  - The ends are first written in small turns to a table beside. On the running node they may be applied in several
    changes, since each only narrows and the file stays until the last, which has the act's id. When applying fails for
    another reason than the disk, the closed state follows. AIO-1092 measures the longest of these changes with 10,000
    ends on the edge class. It has to stay under the 800 ms that a command waits.
  - A row that has changed since keeps an end that is carried over. Only an act that gives that access back leaves the row
    as it is, and only by somebody who may give it back and is not on the list themselves. So a disabled person who
    signs in on site and changes their password is still disabled. What comes after the last journal entry of the
    incoming store that the carry-over file names is after the act.
  - The step only ever closes the remote access switch.
  - While a carry-over file is there, an act that gives or widens access is refused (`access_carry_over_pending`), with
    the reason that the step comes first. Ending access goes on.
- **The last administrator.** A return goes on. A rollback goes on after the warning. A restore that would leave nobody
  is refused before it starts (`access_last_administrator`, `access_last_owner_administrator`), and the step looks again
  after the stop, since somebody may have ended access in between: a restore that would leave nobody is then abandoned.
  The screens of both work it out with the ends applied, and count an only administrator whose new password the incoming
  build cannot take. After a return or a rollback that leaves nobody, a High node alarm names `kelva-node recover`.
- **A replaced store that cannot be read** gives no ends. That is also one that has no journal entry in common with the
  incoming one, and one whose journal cannot be read from that entry to its end, since a damaged entry may be the one that
  ended something. Then the step writes the **closed state** in place of the ends: the remote access switch closed,
  standing access off, the remote flag off every grant, staff included, and every window ended. It also writes the
  journal's new id where one is due, and a notice that nothing could be compared.
  - When the store and its journal can be read but one of the two sections cannot, the ends that are found without it are
    carried over: the operated ones, the waiting rows and the acts in the journal. The closed state is written as well,
    because an ordinary publish may have taken away more.
  - The console command that opens the switch and the review of that start list every live person, grant, token and
    allowed point, whoever's they are, because nobody can tell which of them had been ended. An Administrator goes through the list, on an
    owner-held site an owner administrator, and nobody passes their own line. Where only one is left, a code from
    `kelva-node recover` passes theirs.
  - Until then access that was ended works again **on site**, and so do old passwords, and who had ended it is lost. The
    notice and the list say so.
- **The file with the ends** is in the older of the two builds' layouts, which both know. It has at most 10,000 ends and
  4 MiB, one canonical text and no field that this layout does not have. Anything else counts as a store that cannot be
  read. It holds sign-in secrets, so its mode is 0600, no bundle and no support bundle takes it in, and it is deleted once
  the transaction is synced or the act is abandoned.
- **It holds nothing up.** A return and a rollback go on when the ends cannot be read or written. The next paragraph
  says what the node does then.

**The carry-over file** (design lead, 2026-12-22, AIO-1092). Between the moment an older store can go live and the moment
the ends are in it, access that was closed would be open, and a power cut or a full disk can make that moment long. So a
small file stands beside the live store from before the swap until the ends are in:

- **Its name** has the id of the act: `store/carry-over-<id>`, or `store/carry-over-stop-<id>` where automation has to stay
  stopped. That is every restore and rollback, and a return whose stop switch was tripped or cannot be known. A file never
  replaces another.
- **What it holds:** the act, both builds, which of the known places will have the replaced store (a closed list, never
  a path), that store's journal id and start counter, the incoming store's journal id and last entry, whether that
  journal gets a new id, and the state of both stop switches. It has at most 4 KiB and one strict form, and is written
  under a temporary name, synced and renamed. Every step on it is a `kelva` command.
- **Room for it.** The **spare**, `store/carry-over.spare`, is for a return alone and says "the replaced store is not
  known". The switch makes it before its first rename and is abandoned when it cannot. A return writes its own file, and
  when it cannot, it gives the spare the name of its act. The replaced store then counts as one that cannot be read. A
  return is never refused.
- **A restore or a rollback** writes its own file under the temporary name, and a spare if there is none for the return
  that its window may need, before the node is asked to stop. The hold is written first, then the file. If either fails
  it is refused with the node running, and the answer says how much room is missing and what may be removed.
- **Room for the record.** The updater's record needs none on a full disk. The record has two files of the same fixed size,
  made at install and written in place ("Crash safety").
- **The order of an act:** the node stops; for a restore or a rollback the claims are looked at, and for a restore the
  last administrator; the carry-over file has the stop switches put in and gets its name; the updater's record; the stop
  switches, the ends and the claims of the replaced store into the incoming store, synced; the file away; the swap; the start. When the ends cannot be
  written, the file stays and the act goes on.
- **While a file is there, the node starts without waiting** for the step, and so do the console, the stop switch and
  the release of claims. As ever it needs a store that takes its start entry. The remote access switch counts as closed,
  standing access as off, every window as ended and agents as stopped, whatever the store says. A `carry-over-stop` file
  also counts as a tripped stop of automation. A High node alarm says why, that automation is stopped where it is, and
  names the console command.
  - The name decides this, not the content, so it holds for the spare and for a damaged file too, and a return does not
    stop the automation of a building because a small file was damaged.
  - When the node cannot tell whether a file is there, it counts as a `carry-over-stop` one.
  - A stop switch is not reset while the file is there. The refusal says that the step comes first; otherwise the step
    would trip the switch again minutes later.
  - Such a start does not end the window of a restore.
  - A power cut in a return that also damages the store it would have read leaves both at once: automation stopped and
    remote access closed, so somebody has to come to the site. The alarm says that too.
- **The journal's new id does not wait either.** It is due after every act but the return to a displaced store. The first
  change of the start gives it, while the store still has the id that the file names, so that no reader takes a number for
  one it has seen. For the spare and a damaged file it always gives one, once for each act.
- **The step is done later.** The node unit wants the window unit, which ends at once when there is no file and no
  window. It may be started while the updater still holds the lock, and waits for it. It has the build of the replaced
  store write the file with the ends and the list of its claims, and the running node puts both into its store and then takes the carry-over file
  away. No answer after 10 minutes, a build that is no longer there, an empty place, or a store at that place with
  another journal id or start counter counts as a store that cannot be read: the node writes the closed state and takes
  the file away. So the file stays only while the store takes no write, and each later start tries again.
- **More than one file.** The stricter name holds. The step writes the closed state and takes all of them away, because the
  ends of the first act never came into the store that the second one replaced.
- **The console command that opens the switch** has the step done first, and is refused when that is not possible. The
  switch is set to open last.
- **An act that is abandoned** is struck from the record and takes its own file away before the node starts. The spare gets
  its own name back.

**Ending access while an update is on its way** is published at any time, also after an accepted switch and in the health
window, where nothing else is. The list is closed: the acts of End access and End outside access, turning standing access
off, marking an outside party, the acts that only take authority away ([`configuration-identity.md`](configuration-identity.md)), the undoing of a pairing of the site link
without a handshake, and the undoing of a reachability change that
nobody has confirmed ([`configuration-identity.md`](configuration-identity.md), "The confirm window"). A new build meets
such a change only after a restore, or when damage kept the undo out. A return does not carry the undo over: the old
store still says that the change waits, and the old build undoes it at its own start. Before the node has stopped, the updater
finds the moved head revision and abandons the switch; after that the convert step does. The outcome that the node shows
names the act and who did it. In the window the act stands, and a return carries it over.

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

The state record is written before every step. The record has two files of the same fixed size, `updater/state-0` and
`updater/state-1`, made at install and written in place. Each has a number and a digest, and is synced. Each record is written into both
files, one after the other, before its step. The reader takes the higher number whose digest fits. So a power cut in the middle of a write
leaves the record before it, damage of one file later loses no step, and a full disk stops nothing. States, each meaning that step has started: idle, staged, preflighted, stopping, bundling, converting, swapping,
starting, window, committed, returning, return window, restoring, rolling back; returning, restoring and rolling back also say whether
their swap has begun. The record also keeps the ids of the returns, restores and rollbacks that have begun and whose carry-over file
is still there. Every step can run twice with the same result: a link
rename leaves either link whole, and a store or history step looks, in each directory, at which of the live, converted and pre-update files exist
before it moves one. Of each set the log moves first, with its index, and the database last. A directory is done when the place that the set
comes from has no database any more. Putting back is the exact reverse. So the log of one set never lies beside the database of another.
The mark of the node store ([data-and-service-patterns.md](data-and-service-patterns.md), “Opening the file”) is no part of a set and stays in `store/`.
The updater's steps never write one beside a copy.
The place that the outgoing set goes to is emptied before the record says that the swap has begun, so that no file of an earlier act stays
in it. An act that is abandoned is recorded as such before `next/` is removed, and the next act removes a `next/` that was left.

`kelva-updater-recover.service` reads the record at boot, before the node starts, moves files, and does point 4 of the list below. After a failure of an updater unit it does the whole list:

| Record says | Recovery does |
| --- | --- |
| idle, staged, preflighted, committed | Nothing to move |
| stopping, bundling, converting | The old build, its store and its history SQLite file are untouched: record the update as abandoned, then remove `next/` in each directory; the node starts as before |
| swapping, starting | Finish the swap in each directory and the links; the node starts as the new build and the window unit opens a full window |
| window | Nothing to move; the window unit reopens the window with what is left of it, at least 5 minutes |
| returning, the swap begun or not | Finish the links and the swap of the return in each directory |
| return window | Finish any file step; the window unit reopens the window |
| restoring, rolling back, the swap not begun | Record the act as abandoned; the live store is still the one that ran, and the node starts on it |
| restoring, rolling back, the swap begun | Finish the swap in each directory and the links; the window unit reopens the window |

**When the updater itself fails** (design lead, 2026-12-25, AIO-546). An updater unit that crashes, is killed or runs into its time
bound can leave the hold behind, and then neither the service manager nor the console can start the node. A return happens with nobody
there.

The record has one more mark, **a start is owed**. The updater sets it before it writes the hold, and takes it out only after it has
asked the service manager for the start of the node. It does not hang on the state, so it also holds for an act that is abandoned. The
recover unit sets it before it writes a hold as well, so no hold ever stands without the mark. An act that is abandoned is recorded as
such before the start is asked for. An act that is refused takes the hold away, asks for the start as every other act does, and then takes the
mark out: the node may have crashed meanwhile, and its restart have met the hold.

After a failure, without a boot in between, the recover unit does this in order:

1. It ends every step on node data that the failed unit left running.
2. When the record says stopping, or returning, restoring or rolling back with the swap not begun, the node may still run, be in the
   middle of its stop, or be about to start again after a crash. In these four states the recover unit first sets the mark and writes the
   hold, whether the node runs or not. Then it asks a node that runs or is starting for the stop of that act, and waits for its end as the
   act does, before it moves a file. A second request for the same stop changes nothing. Without this wait, a start would find a node that still runs, and that node
   would then end with nobody to start it.
3. It does what the table says for the record, and writes the window's file where a window is open or about to open.
4. When a start is owed, it takes the hold away, asks for the start of the node and the window unit without waiting for either, and then
   takes the mark out. In every other case it leaves the node as it is, so a node that a person has stopped stays stopped. It asks for the
   window unit whenever the record has a window open, also when no start is owed.

At a boot it does point 4 too. The service manager starts the node then in any case, and a second request for the same start changes
nothing, but a mark that stayed would later start a node that a person has stopped. Point 4 also asks for the start of the console
socket unit, before that of the node: at a boot that unit may have met the hold, and nothing else would start it again.

When the recover unit fails too, the service manager runs it again, after 1 s at first and then at most 60 s apart, for as long as it
takes. Its time bound is 10 minutes, twice the budget of a stop. The window unit has a time bound as the request unit has one: the length
of its window and 30 minutes. So no unit that hangs keeps the node down for ever. The service manager also starts a window unit that failed
again by itself, and that one waits for the lock. So no window stays open with nobody to watch it.

**A person who stops the node** in a window causes no return. A stop is a person's when two things hold:

- The node's own `end` line in the start log has one of the fixed causes of a stop signal or of a console stop ([supervision-recovery.md](supervision-recovery.md),
  “The start log”). That includes a stop that a second signal cut short, and one that was not done after four minutes: a person wanted the node
  down, and what it left on the equipment is there as after the same stop outside a window.
- The service manager's result is a success or an exit code. A stop for a signal that leaves a value on a silent device ends with exit code 1, and one that is
  not done with 3; a person's stop through the node has an exit code of its own for both. A time bound, a kill, a crash and the watchdog are not a person's.

Neither is enough alone. A start or a stop that ran into its time bound gets the same signal and may end cleanly too, but the result stays that
of the time bound. A build that ends by itself with exit code 0 has no such line, and the window returns it like any other that failed.
A line that is missing, on a full disk for example, counts the same: a node that stays down unnoticed is the worse mistake. A build that crashes
in the middle of a person's stop is returned as well.

At a person's stop the window unit gives the lock back, does not end, and waits for the next start of the node. So a `systemctl restart` does not leave
the new build without anybody to watch it. Its time bound does not count meanwhile: the unit is of `Type=notify` and asks the service manager
for more time (`EXTEND_TIMEOUT_USEC`), again and again, for as long as it sees the node stopped. At that start it takes the lock again and watches for what is left of the window, 5
minutes at least. While it waits, the recover unit can get through, and a request for an act gets `busy`, because the record has a window
open. A stop while an act or its recovery is under way does not last: every act ends with a start of the node.

**When neither file of the record can be read,** the recover unit moves nothing. Only a wrong digest in both files counts as that. When a
file cannot be read because of an error of the disk, the unit ends with an error, so it runs again.

- Without a hold no file was being moved. The unit begins the record anew as idle, takes `window.json` away and asks for the start of the node, which may be owed. A
  window that was open is over then: the build that runs stays, and the result and the node's alarm say so. A node that a person had
  stopped starts here too. Nobody can tell the two apart any more, and a node that stays down unnoticed is the worse mistake.
- With a hold it leaves the hold and the node down, says so in its log and in the result, and ends without an error. Nobody can tell
  whether the stores are whole. The guide says what a person looks at before taking the hold away.

**How this was tried.** A small program goes through every order of the steps above, with a kill, a crash, a power cut, a read error or a
damaged record between any two. With two faults of any kind, and with three when none of them damages both files of the
record, no node stays down for good, none starts on stores that are half moved, and no window stays without its unit. The first pull request of AIO-546 brings it along as a test.
A second one does the same for one slot of a device and the claims of a build
that crashed, and a third for two ledgers and one slot, in an update, in a restore that fails and in one that stays. They come along too. Of
the cases with a list, only the device that rounds stays for a person. All leave out virtual arrays,
leases that run out while the node is down, the ends of access in the carry-over file, a rename that was not synced, how long things take, and the console socket unit.

**The carry-over file at recovery.** In every state recovery has a `kelva` step look for these files, with a limit of 10 s,
because it runs before the node's start; past it they stay. The step takes away each file whose id is not among those in
the record, gives a spare its own name back, and removes what stands under a temporary name. When the record was begun anew it has no
ids, so the step takes no file away and each one does its work. So a power cut between a
file and its record leaves nothing behind, and an act that was just recorded as abandoned takes its file with it. Every
other file stays, also when the record says idle or committed, because the step it stands for has not been done.
The window unit first does the same look at the record, and takes away each file whose id is not there, by the same rule, before it
reads anything, since recovery may have run out of its 10 s.

One lock, `updater/lock`, is held by every run of the request, recovery and window units. A second request during a run or a window gets a
`busy` result, by the lock or by the record. Two updates never run at once.

## The seam with restricted start

An end inside the window belongs to the updater and never counts toward restricted start. The updater returns to the previous build after it,
unless it was a planned restart or a person's stop, one that was not done included. The count of three unclean ends in 30 minutes runs only on a committed build and
starts afresh after a return. An unclean end in the return window counts, but for one that a frozen service caused (supervision note, "Restarting the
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
- systemd keeps the first failure of a unit as its result, so a time bound stays one when the node then ends with an exit code. Read in the
  source of versions 255 and 257 by the build lead, not tried.
- `systemd.service(5)`: a service of `Type=notify` that sends `EXTEND_TIMEOUT_USEC` runs past `RuntimeMaxSec=`. Read, not tried;
  AIO-546 tries it.
- Whether the service manager lets root with an empty capability bounding set start transient units as another
  user was not tried; AIO-546 checks it first.
