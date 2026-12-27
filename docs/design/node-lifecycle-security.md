# Kelva design note: node lifecycle and platform security (AIO-177)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: first draft for the owner’s review, 2026-12-19. All nine owner questions were answered on 2026-12-19, eight as recommended; releases are signed keylessly in CI (question 4). The owner accepted the note on 2026-12-19; build issues are AIO-263 to AIO-279. Design only: nothing here is built or measured. Tracked on AIO-177; it also carries the agent-lease wait proposed on AIO-64. Amended 2026-12-20 after the station and platform split pass: a separate node updater, not the node, installs builds, switches and returns (owner questions 10 to 12, all as recommended). The updater has its own note, [`node-updater.md`](node-updater.md), which wins on the updater where the two differ.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** Interface roles become management, field, both, remote and service. A remote interface serves HTTPS with origin remote and no BACnet, except the foreign-device port of an open remote tunnel after the first release; a service interface serves no HTTPS. The rule that the node never routes between management and field now holds for IP only: an Engineer may open a time-boxed, audited, read-only BACnet routing session from a service interface, or from the management network where a site setting allows, once the BACnet stack can refuse forwarded writes. Every write still passes command authority. Remote ranges and interface roles cannot be changed from a remote session. The exposure statement and firewall profile list remote and service interfaces and any open routing session.

**Amended 2026-12-20 by [certificates-and-keys.md](certificates-and-keys.md)** (AIO-576, owner questions 1 to 8 of that note): the HTTPS listener is TLS 1.3 only by default, with TLS 1.2 an off setting; the node signing key is a pair, Ed25519 and ML-DSA-65; the site authority is the offline `kelva authority`, with one issuing CA for the listener and one for BACnet/SC; node-issued listener certificates live 90 days. Where this note and that one differ on certificates, keys or key exchange, that one wins.

**Amended by [releases-and-channels.md](releases-and-channels.md) (owner, 2026-12-20).** The release workflow, the manifest's fields and the exact identity check (workflow and tag equal to the manifest's version, source ref and digest, a GitHub-hosted runner, the numeric repository and owner identifiers, and a timestamp authority's timestamp), the signed release index with its 14-day expiry, the `stable` and `candidate` channels, choosing a version at first install, the update screens and the four update policy settings are in that note, which wins on them. The table of what a release contains is replaced there (it adds the release files, the assistant's artefacts and the laptop tool archive). A Sigstore log rotation no longer needs a package upgrade: each release file carries Sigstore's TUF metadata, which the updater walks offline from a root the package ships before it checks the manifest. The Debian package comes from the GitHub release only in the first release.

**Amended by [certificate-tooling.md](certificate-tooling.md) (AIO-785, owner, 2026-12-20).** ACME for the listener arrives at v0.17 with the `tls-alpn-01` challenge on port 443, only against an ACME server that reaches the node on the site network; the DNS challenge for public names stays after the first release. While an ACME server is set, the exposure statement gains an outbound row for that server (through the egress guard) and notes that inbound 443 also answers the server's challenge while an order is open.

**Amended by [site-link.md](site-link.md) (AIO-51, owner, 2026-12-20).** Beside the two listeners below, a third is the site-link listener: origin remote, road `site-link`, serving the routes of the management listener to sessions that arrive through the relay. While a link is paired, the exposure statement gains outbound rows for the relay names on the signed relay list (UDP and TCP 443; amended 2026-12-24), the ACME certificate authority, the Certificate Transparency monitor and any named proxy, and the firewall profile allows exactly those. Each listener also serves the node's signed listener key statements at `/.well-known/kelva/keys`.

**Amended after the cross-note pass (design lead, 2026-12-21; AIO-825, AIO-826, AIO-827, AIO-831).** The exposure statement's outbound table is the one list of the egress guard's clients and gains the rows the other notes promised (ACME, agent client metadata, the release index and files, browser push, the OpenADR VTN, the site link). The listener table gains the agent socket and the site-link listener, and the file layout the agent socket and the assistant marker. Scheduled bundles go to the archive target when one is set (owner, 2026-12-21), and the posture view's chain head age has a defined source (threat-model.md, F10).

**Amended by [logging.md](logging.md) (AIO-796, owner, 2026-12-20).** The node keeps its own bounded log store under `/var/lib/kelva/logs/`; warnings and worse, and everything before the store opens, still go to the system journal. Levels are operated site settings scoped by site, network or device, and equipment, with timed raises and flight-recorder triggers; logs may be sent to OpenTelemetry and syslog destinations a site adds, each an outbound row of the exposure statement below. The first-boot setup code is printed on the console and the system journal as before, never through the log. The support bundle reads its 7 days of logs from the log store.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** The assistant reaches the node on a second local socket, the agent socket `/run/kelva-agent/agent.sock`, in its own directory (`tmpfiles.d`, owner `kelva`, group `kelva-agent`, mode `0750`), made by the socket unit `kelva-node-agent.socket` with `PartOf=kelva-node.service` and `RemoveOnStop=yes`, so a connection never starts a stopped node. It accepts only the `kelva-assistant` user by its peer credentials, with origin site network and road `local-agent`, and serves the token endpoint, `/mcp`, the event stream and the assistant's two queue operations. Its row joins the listener table and the exposure statement. The node package ships the `kelva-agent` group, the socket unit and the directory entry; the `kelva-assistant` package, its user and the root-owned marker `/usr/lib/kelva/assistant.enabled` join the file layout. The model provider row lists each role's endpoint host, which the assistant's heartbeat carries. With AI off: a box that never opted in holds nothing that can call a model; with the package installed and AI off, the assistant is parked and makes no model call. The assistant runs on the node box only, and no QUIC or HTTP/3 listener is opened for it.

**Amended by [snmp-driver.md](snmp-driver.md) (AIO-812, owner, 2026-12-21).** After the Modbus driver, the SNMP driver may open a notification listener on UDP 162, field interfaces only, off by default and turned on in the node settings file, on the box only. It accepts traps and informs only from the site's configured SNMP devices, and an accepted notification only makes the driver poll that device now; it never sets a value. While it is on, it is a row of the listener table, the exposure statement and the firewall profile.

## Summary and recommendation

The node is one Linux service that opens one HTTPS listener and the BACnet port, sends nothing anywhere unless a person sets it up, and only ever installs a build signed by the project. Every update is proven on the box beside the running build before it takes over, and it steps back on its own only inside a short health window. This note covers the parts of FS-24 (platform security) and FS-28 (node lifecycle) that the configuration note (AIO-17) left open.

- **One service, two architectures.** A Debian package and a plain archive for x86\_64 and arm64 Linux with systemd. A container image for the bench and evaluation only. The edge reference box is chosen (owner, 2026-12-22, AIO-21; [performance-budget.md](performance-budget.md), “The three hardware classes”).
- **Two listeners, bound by interface role.** One HTTPS listener serves the workspace, the API, the event stream and, with AI on, MCP. BACnet/IP listens on the field side. With two network interfaces, the HTTPS listener never opens on the field side (owner question 1).
- **The node makes its own listener certificate at first boot** from a small authority of its own, limited to its own names, whose fingerprint only someone at the box can read. A phone trusts it once from a QR code. A site may replace it through a signing request to its own authority, or from v0.17 through an ACME server on the site network; ACME with a DNS challenge comes after the first release (owner question 2; [certificate-tooling.md](certificate-tooling.md)).
- **BACnet/SC comes at v0.17, after the first release, as a node joining a site’s hub,** with a certificate from the site’s authority. The node runs no hub and no direct-connect listener in v1 (owner question 3; moved out of the first release by the owner on 2026-12-22).
- **Releases are signed keylessly in CI.** Sigstore ties each signature to the Kelva release workflow, and the node checks it offline (decided, owner question 4).
- **An update installs beside the running build,** requalifies every deployment in check mode, then switches. It returns to the previous build and the pre-update store copy by itself only inside a 15-minute health window (owner question 5). A small **node updater** outside the node process does the install, the switch and the return, because a build that crashed cannot roll itself back (decided 2026-12-20).
- **The key that protects the secrets table is sealed to the box’s TPM** where there is one, else held in a root-only key file outside the store (owner question 6).
- **When the identity provider is down,** node sessions carry on and people with a linked local credential sign in, if their last sign-in through the provider is within 30 days. At least one local administrator with no such link always exists, and on an owner-held site that is one of the owner's (owner question 7; owner, 2026-12-21).
- **Nothing leaves the node by default.** No telemetry, ever; the update check runs only once a person turns it on (owner question 8).
- **An update waits for agent leases for at most 60 minutes,** refusing new agent claims meanwhile (owner question 9).
- A CycloneDX software bill of materials ships with each release and is served by the running node. Health is published as points, with node alarms. The audit trail is kept for the node’s life. IEC 62443-4-2 security level 2 is the design target, with no claim. A standby pair is left for after the first release.

## Decisions this note respects, and its scope

These are settled and are not reopened here.

| Decision | What it means for this note |
| --- | --- |
| Backup bundle encrypted to a recovery key the building owner holds; restore kinds replace and copy; a restored node starts with automation stopped (AIO-17) | The update path takes a configuration bundle first and reuses the restore preflight. Going back after the health window is a restore |
| First boot opens a 60-minute setup window, from the moment HTTPS first opens on a management interface, with a code printed on the console and journal, never through the log store or a log destination ([logging.md](logging.md)); local accounts and OpenID Connect; no default password, no shared account, no hidden administrator (AIO-17) | The listener certificate fingerprint is shown beside the setup code. The fallback when the identity provider is down uses local accounts only |
| Session origin comes from the listener a request arrived on, never a header; Emergency only on the site network or the console (AIO-15, AIO-17) | Listeners are bound per interface role, so origin stays meaningful |
| Store conversions begin with the first candidate of v0.12; no downgrade path, only restore of an earlier bundle (AIO-17) | The health-window return uses the untouched pre-update store copy, which is not a downgrade |
| One preflight for update and restore; an update stops and lists deployments that fail requalification; a person may continue (AIO-17, AIO-31) | Taken as given; the update path adds the health window and the agent wait |
| Planned restarts keep claims and check each against the device at start-up; orphan slots are listed, never released; stop switches survive a restart (AIO-15) | Reused unchanged. This note adds the start-up grace for warming instances |
| systemd watchdog restarts a hung node; snapshots are refused across engine versions; after an engine change every instance starts fresh, from time zero (AIO-7) | The service unit is Type=notify with a watchdog. Every update with an engine change starts instances fresh |
| Schedules hold up to 60 minutes, then release, when the clock is untrusted; device time sync only for opted-in devices (AIO-56) | The node reads clock trust from the operating system’s sync state |
| MCP lives inside the node and is not mounted with AI off; any model runs outside the node (AIO-18) | With AI off, the exposure statement has no model provider and no MCP route |
| History on site has no retention cap and an open export (AIO-55) | The audit trail follows the same rule |
| Occupants reach the node only through a tenant app’s service identity (AIO-18) | The node holds no occupant accounts |
| Remote access relay and self-hosting open; the hosted relay is commercial; the site link is FS-29, Next | No inbound path from the internet in v1 |
| Regulated compliance (21 CFR Part 11) is designed for and certified later | Hooks only, no claim |
| No rush to 1.0; surfaces stay flexible | Support covers the latest release only until 1.0, and v0.5.2 until v0.12 |

**In scope:** platforms and packaging, the service unit and file layout, listeners and the exposure statement, certificates, BACnet/SC, key storage, signed updates and the update path, health and diagnostics, time, the identity provider fallback, audit retention, occupant data, the security target, the bill of materials and update policy, decommissioning and the standby pair.

**Out of scope, with the owner:** the permission check on Cedar (AIO-113); remote access and the site link (FS-29); the requalification check itself (AIO-64, answers proposed in the loose ends doc); the screens that show these things (AIO-175, AIO-176); the reference hardware (AIO-21).

## Platforms, packaging and file layout

The node runs on Linux with systemd, on x86\_64 and arm64, and is tested on the current Debian stable and Ubuntu LTS releases, and, once the bench has it, on the edge reference box with the board maker's own 64-bit system, which is built on Debian (design lead, 2026-12-22). Other distributions with systemd are best effort. Windows and macOS are development targets only; the runtime host already relies on the systemd watchdog.

### What a release contains

| Artefact | For | Notes |
| --- | --- | --- |
| Debian package per architecture | Production installs | Installs the service unit, the user and the directories below. The normal path |
| Plain archive per architecture | Other distributions, appliance builders | The same binary and unit file, installed by hand |
| Container image | The bench, demos, evaluation | Not for controlling a building: BACnet broadcast, interface roles and the watchdog all need host networking and systemd, which most container setups hide |
| Bill of materials, build provenance, signed metadata | Every install and every reviewer | See Signed updates, and Security target |

The binary is `kelva-node`, with the web workspace built into it. The `kelva` command line tool is in the same package. TLS is rustls throughout; nothing depends on the system’s OpenSSL. The assistant is its own package, `kelva-assistant`, which the owner decided on 2026-12-19 (AIO-161; [assistant-process.md](assistant-process.md)).

### The service unit

- `kelva-node.service`, `Type=notify`, with `WatchdogSec` as the runtime host note sets. It restarts after `RestartSec=1s`, doubling to 60 s, with no start limit, so the node is never left down; only the exit code of a person's stop through the node is in `RestartPreventExitStatus=`; repeated crashes lead to the restricted start of the supervision note ([`supervision-recovery.md`](supervision-recovery.md)). `TimeoutStopSec` is above the stop budget (about four minutes of paced releases), and the node asks for more with each ping of a stop, whether or not releases make progress (`EXTEND_TIMEOUT_USEC`, the supervision note). A start asks in the same way before each of its steps, so the unit sets no `TimeoutStartSec`: no figure in the package has to follow the steps of a start. The unit runs no check of the file or the site before the node (`ExecStartPre=`), because the node checks both itself and from v0.6 releases what it still holds before it ends ([configuration-identity.md](configuration-identity.md), “The node settings file is kept small”).
- Runs as its own system user `kelva`, never as root. The only capability it keeps is binding privileged ports: TCP 443, and UDP 162 while the SNMP notification listener is on ([snmp-driver.md](snmp-driver.md)).
- Hardened with systemd’s sandbox settings: no new privileges, read-only system directories, write access only to its own directories, private temporary files, no access to home directories, address families limited to IP, Unix sockets and netlink, and the system-service call filter. The clock is read, never set: the unit has no `CAP_SYS_TIME`, but it leaves `ProtectClock=` off and adds `adjtimex` and `clock_adjtime` to the call filter. Both settings would otherwise block the call that asks whether the clock is synchronised (AIO-83), and by default the filter ends a process that makes a blocked call.
- The unit has `RequiresMountsFor=/var/lib/kelva/store` (AIO-1157, not tried yet), so on a box that mounts the store from a disk of its own the node does not start while that disk is missing. Without it, it would find an empty folder on the boot disk and begin a new store there: the mark that there was one lies on the missing disk ([data-and-service-patterns.md](data-and-service-patterns.md), “Opening the file”). systemd knows only mounts that the box has declared, as in `/etc/fstab`. A disk of its own is mounted at `/var/lib/kelva`, never at `store/` itself, because a restore and the move to a new store layout rename that folder; the setting covers every mount above the path. systemd takes the path as it is written, so a site whose `path` or link leads elsewhere adds that place with a drop-in, for the updater's units as well, and the install guide says so. When the disk is back the node has to come up without a person, which systemd may not do by itself; that is tried first (AIO-1157). The updater's units that touch the node's folders have the same setting ([node-updater.md](node-updater.md), “Units and sandbox”).
- A memory limit is a node setting, so a leak on a small board ends in a watchdog restart, not in the kernel killing something else: `MemoryHigh` throttles and raises a node alarm, `MemoryMax` with `OOMPolicy=kill` ends the whole unit. A limit holds only where the kernel's memory control group is on, and the edge reference board's own system starts with it off (`cgroup_disable=memory`): systemd then takes the setting and nothing enforces it. So the package's install step and `kelva setup` check that the unit's control group has the memory controller. Where it has not, they name the change to the kernel command line and that a restart of the box follows: add `cgroup_enable=memory` on the board maker's kernel, or take `cgroup_disable=memory` away where the box's own settings have it; they never edit a boot file themselves. The node checks again at every start and, while a limit is set and not enforced, holds the node condition “memory limit not in force” (Medium). The node also compares its own resident memory with the `MemoryHigh` figure, so that alarm does not need the kernel. Resident memory leaves out what the kernel holds for the node, such as the buffers of its connections, which a limit of the control group counts. So where the limit is not in force the alarm comes later, by as much as those hold. The assistant's unit has the same check. On the reference image systemd also drives the board's hardware watchdog.
- The start log: the node writes its own `start` line before it opens the store, and its own `end` line with the cause when it ends the process itself (a core fault, a planned restart, a console stop) or stops for a signal. `ExecStopPost=` writes an `end` line, from the exit status systemd passes, only when the node did not: it checks under the file lock that the last line for this start is not already an end. So each start has exactly one end, and a killed node still gets one. The log is defined in the supervision note ([`supervision-recovery.md`](supervision-recovery.md)), "Restarting the process".
- A stop signal (`SIGTERM`, from `systemctl stop`, a host shutdown or a package upgrade) is always a planned shutdown and releases claims, paced (command authority); the node never reads intent from a signal. Claims are kept only when the node ends the process itself after an in-band request, with one row per reason: `node.restart` (its own exit code, restarted on failure) keeps them; a console stop for an update keeps them; a console stop for a return from an update releases those whose value was sent since the switch, and one from a restore or a rollback all; a console stop for a restore or a rollback releases all ([`node-updater.md`](node-updater.md)). The unit restarts on failure only, so a clean stop is never restarted in the middle of an updater step.
- The parser child of [`supervision-recovery.md`](supervision-recovery.md) (“Untrusted heavy work”) has a socket unit and a templated unit of its own, `kelva-parser.socket` and `kelva-parser@.service`, from v0.4 (AIO-544, not tried yet). systemd gives each run a user of its own that exists only for that run, with no network and no access to `/var/lib/kelva/` but the installed build that it runs.
- Beside it the package installs the node updater, its units and the Sigstore trusted root, which with the seed release and the links in `/usr/bin` are the package's files; builds are not ([`node-updater.md`](node-updater.md)).

### File layout

| Path | Holds | In the bundle |
| --- | --- | --- |
| `/var/lib/kelva/builds/<version>/` | Each installed build, side by side, written only by the node updater: owned by root, not writable by `kelva`. Links `current` and `previous` name the running and the previous build; two are kept. Under `/var/lib` because the package manager owns `/usr` and would not know these files; an install on a host that mounts `/var` with `noexec` is refused with that reason | No |
| `/usr/lib/kelva/`, `/usr/share/kelva/` | The node updater, the seed release and the Sigstore trusted root; owned by the package manager | No |
| `/var/lib/kelva/updater/`, `/var/lib/kelva/updater-out/` | The updater's root-only state record, lock and preflight records; its result file | No |
| `/etc/kelva/node.json` | Node settings (AIO-17), including interface roles and listener ports | Yes |
| `/var/lib/kelva/store/` | The node store: one SQLite file for configuration, ledger, journal and audit (loose ends decision). Beside it, in the same directory, the copies the updater's steps keep: `next/`, `pre-update/`, `failed-<version>/`, `displaced/`, `prepared/`, and the carry-over file | Yes (the live store only) |
| `/var/lib/kelva/history/` | Sealed, late and catalog files, in `archive/` the temporary files of copies to and from the archive target (left out of a bundle), and in `db/` the hot history store's SQLite file with the updater's copies beside it ([node-updater.md](node-updater.md); AIO-55) | Full bundle only |
| `/var/lib/kelva/restore/` | From v0.5.2: what `kelva-node restore` builds, and the record of its moves while they are not finished; owned by root ([configuration-identity.md](configuration-identity.md), “The last step of a restore on a stopped node”) | No |
| `/var/lib/kelva/layout-1/`, `/var/lib/kelva/before-restore-<number>/` | What such a restore put aside: the site of v0.5.2 on a box that moved to v0.12, or what a node without a site had made. Only a person removes them | No |
| `/var/lib/kelva/keys/` | Wrapped data key, listener and BACnet/SC private keys, encrypted; mode 0700 | Wrapped to the recovery key only |
| `/var/lib/kelva/updates/` | The node's inbox for the updater: `request`, and at fixed name the offline release file (a restore's prepared store is in `store/prepared/`); owner `kelva`, mode `0750` | No |
| `/var/lib/kelva/` itself | Owned by root, mode `0755`, not writable by `kelva`, so the node cannot rename away the updater's directories; each subfolder the node writes is its own | No |
| `/run/kelva/health.json` | The state of both stop switches, from v0.6 (AIO-1094), and the node's readiness for the updater's windows, from v0.12. Rewritten every 10 s and at once when a switch changes | No |
| `/run/kelva/ended-access.json` | Access that was ended and that the store has not taken yet, from v0.6 (AIO-1130). There only while there is such an act ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”) | No |
| `/var/lib/kelva/lifecycle/starts.log` | The start log: one line per start and end, read by the node for restricted start and by the updater for the health window (supervision note) | No |
| `/var/lib/kelva/lifecycle/node.lock` | The lock for the whole box, from v0.6 (AIO-1274), with the path of the store whose node may still have values on the equipment; owner `kelva`, mode `0600`. Only a person empties it ([supervision-recovery.md](supervision-recovery.md), “One node for a box”) | No |
| `/var/lib/kelva/logs/` | The log store: compressed segments of the node log with their indexes, bounded by age, size and the daily write share ([logging.md](logging.md)) | No |
| `/var/lib/kelva/files/` | The file store: photos, documents, floor plan images and controller files (each of those encrypted), each named by its digest, with uploads in `incoming/` and derived previews in `previews/`; bounded by `files.max_size`; owner `kelva`, mode `0750` ([file-store.md](file-store.md)) | Full bundle; floor plan images in both |
| `/var/lib/kelva/incoming/` | Uploads that are no attachment, until their job ends or 24 hours: imports, a restore bundle, a release file. Emptied at each start; owner `kelva`, mode `0700` ([api-agent-interface.md](api-agent-interface.md)) | No |
| `/var/lib/kelva/bundles/` | Scheduled bundles and `index.json`, one entry per bundle (file name, digest, time made, time its archive copy was verified), rewritten atomically. Kept under the bundle retention box setting ([configuration-identity.md](configuration-identity.md), "Where bundles go"; AIO-827) | No |
| `/var/lib/kelva/cache/graph/` | The Brick view's Turtle files (AIO-531): the current revision's and the last that passed its check, at most 256 MiB each; owner `kelva`, mode `0750`; safe to delete, since the current one is rewritten on request | No |
| `/run/kelva/console.sock` | The console socket for the `kelva` tool on the box, made by the socket unit; owner `kelva`, group `kelva-admin`, mode `0660`; origin “console” | No |
| `/run/kelva-box/number` | The machine's number, from v0.6 (AIO-1275): read as root by a step of the service unit before each start, which removes an older one first and never refuses the start; owner `root`, group `kelva`, mode `0640`, in a directory of root's ([configuration-identity.md](configuration-identity.md), “A store that starts in another box”) | No |
| `/run/kelva-agent/agent.sock` | The agent socket, made by the node's socket unit `kelva-node-agent.socket` in a directory from a `tmpfiles.d` entry (`kelva:kelva-agent 0750`); owner `kelva`, group `kelva-agent`, mode `0660`; origin site network, road `local-agent` ([assistant-process.md](assistant-process.md)) | No |
| `/run/kelva/parser.sock` | The parser child's socket, made by its socket unit from v0.4 (AIO-544); owner `kelva`, mode `0600`, so only the node connects | No |
| `/usr/lib/kelva/assistant.enabled` | The root-owned marker the `kelva-assistant` package installs, mode 0644; the updater fetches the assistant release only while it exists | No |
| `/run/kelva/`, a file system in memory | Made at boot by `tmpfiles.d`; owner `kelva`, group `kelva-admin`, mode `0750`. The memory tier of the instance snapshots (AIO-196) is a subdirectory with mode `0700` | No |

Logs go to the node's own log store, and warnings and worse also to the system journal ([logging.md](logging.md), owner question 1).

**The console socket and its group** are made by the package and systemd, never by the node (decided 2026-12-19, design lead; AIO-263):

- A `sysusers.d` file in the package creates the system user and group `kelva` and the group `kelva-admin`. That group starts empty. The install guide tells the installer to add the people who may use the console. Root can always connect.
- A `tmpfiles.d` entry creates `/run/kelva` at boot. The service does not use `RuntimeDirectory=`: systemd removes such a directory when the service stops, and three things in it have to survive a restart of the service, a crash included: the snapshots, the state of the stop switches in `health.json`, without which a stop that the store never took would be lost ([command-authority.md](command-authority.md), “The stop switches”; AIO-1094), and from v0.6 the ended access that the store never took ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”; AIO-1130). The console group cannot read the snapshots, because their subdirectory belongs to `kelva` alone.
- A socket unit, `kelva-node-console.socket`, listens on `/run/kelva/console.sock` and hands the open socket to `kelva-node.service`. The node never creates the socket file and needs no extra rights for it. Both units carry `ConditionPathExists=!/var/lib/kelva/updater-out/hold`, so a connection cannot start the node while the updater has it stopped for a swap (node updater note).
- The node reads the connecting process’s user from the socket (`SO_PEERCRED`) and records it in the audit beside the origin “console”. Membership of `kelva-admin`, or being root, is the proof of presence that the configuration and identity note relies on.

## Listeners and the network exposure statement

The node opens these, each in the table below: the HTTPS listener on management interfaces; BACnet/IP on field interfaces where a network is configured; two local sockets, the console socket and, while the assistant package is installed, the agent socket; and, while a link is paired, the site-link listener, which takes sessions over the node's own outbound tunnel and opens no port. After v0.12 First release a hosted BACnet/SC integration hub adds one more where a hosted SC network is configured ([sc-integration-hub.md](sc-integration-hub.md)), and the SNMP notification listener one more, on field interfaces, where a site turns it on ([snmp-driver.md](snmp-driver.md)). The node needs no outbound connection to run. Everything else it reaches is something a person configured, and the node can print that list as it stands.

### Interface roles

Node settings give each network interface a role: management, field, or both. On a box with one interface the install writes it with both roles into `node.json`. On a box with more than one, the usual building layout, the HTTPS listener opens only on management interfaces and BACnet only on field interfaces (decided 2026-12-19, owner question 1). Until a person has set the roles on such a box, at the console with `kelva setup` or in `node.json`, the HTTPS listener opens on none of its interfaces (decided 2026-12-19, owner; AIO-264). The node never routes IP between them (BACnet routing sessions are the one fenced exception; see remote-administration.md), and the package warns at install when the operating system has IP forwarding on.

**The host firewall of v0.5.2** (design lead, 2026-12-24, AIO-1158). The package of v0.12 makes the profile from the exposure statement, which comes at v0.11.2 (AIO-268). Until then the package has a smaller one, made from the interface roles, for a node that only reads:

- **On by default.** HTTPS and SSH come in on management interfaces only, BACnet on field interfaces only, and the box passes nothing between them. Outbound it allows BACnet on the field side, and DHCP, time servers, DNS and the operating system's updates. Answers to what the box asked for come in, and the ICMP that IPv4 and IPv6 need passes. SSH is port 22, or the port that a key of `node.json` names.
- **A box with one interface** gets one profile that serves both sides, and the node says that they are not separated.
- **Who writes it:** a small unit of the package that runs before every start of the node, a restart by its watchdog included, and before the network comes up when the box starts. It has a user of its own with `CAP_NET_ADMIN` and no other capability. That user is in the group `kelva`, so that it can read `node.json`, and its sandbox hides the node's directories. It reads the roles and the ports from the file and writes the whole profile anew. So a changed role holds from the start of the node that takes it up, and never for one of the two alone.
- **While no interface that the box has carries the management role,** SSH comes in on every interface without a role, and never on one that has the field role alone. So a box with more than one interface and no roles yet takes SSH on all of them and nothing else, and the node opens no listener then either. A role for an interface that the box does not have, a typo or the name of a card that was replaced, counts as no role: the card that is really there has none, takes SSH, and the field side stays closed. The node shows a condition that names the interface. That keeps whoever installs it from being locked out, and the box's own console is always a way in.
- **An interface that comes up after the unit has run,** such as a USB card or a VLAN that the network service makes. The rules for a role name the interface as `node.json` has it and are written whether it is there or not, so they hold from the moment it comes up. Two things depend on which interfaces are there when the unit runs: the profile of a box with one interface, and the extra opening for SSH. Both name the interfaces that they are for. So neither covers one that comes up later: a USB card for the controllers does not get the profile of the only interface, and a card without a role gets no SSH. The unit does not run again for a new one. What it wrote stays until the next start of the node, and the condition says so. So that a box whose only card comes up late locks nobody out, the install writes the only card with both roles into `node.json`, and its rules go by name. While no card is there at all, SSH comes in on every interface but one that has the field role alone, and nothing else does.
- **Turning it off** is a key of `node.json`, for a site that has a firewall of its own. The node records the change in the journal at the next start and shows for as long as it holds that the profile is off.
- **A profile that could not be loaded** does not keep the node from reading. The node shows a condition that says so.
- **A `node.json` that is refused** opens nothing and never turns the profile off. The unit reads the file with the node's own reader and its limits, puts no text of the file into a rule but interface names that have the kernel's form, and changes only its own table, as a whole or not at all. With a refused file the profile in force stays. A box that has just started has none yet and gets SSH in on every interface and nothing else. The node does not start with such a file either.
- **Who may write `node.json`:** root alone. It belongs to root and the group `kelva` with mode `0640`, so a node that was taken over cannot open its own firewall.
- **The unit leaves its result** in `/run/kelva-firewall/`, where the node reads it and cannot write it: loaded, off, refused or failed, with the roles and the ports it used. The node compares them with its own at the start and shows a condition when they differ or the result is not there.

Roles also fix origin. A request on a management listener has origin “site network”; on the console socket, “console”. On the agent socket it is “site network” with road `local-agent` ([assistant-process.md](assistant-process.md)); on the site-link listener, “remote” with road `site-link` ([site-link.md](site-link.md)), so Emergency and fresh sign-in rules hold on every door.

### What listens

| Listener | Port (default) | Interface | Serves | When open |
| --- | --- | --- | --- | --- |
| HTTPS | TCP 443 | Management | Over HTTP/2 or HTTP/1.1: workspace, `/api/v0`, event stream, `/healthz`; `/mcp` only with AI on; the read-only Haystack view at `/haystack/` only while its setting is on (AIO-531) | Always, once a box with more than one interface has its roles |
| Console socket | Unix socket, mode `0660`, owner `kelva`, group `kelva-admin` | The box only | The `kelva` tool with its setup and status screens, recovery: the operations marked for the console and the console's own list ([api-agent-interface.md](api-agent-interface.md), “How the node serves a request”) | Always |
| Agent socket | Unix socket `/run/kelva-agent/agent.sock`, mode `0660`, owner `kelva`, group `kelva-agent` | The box only | The assistant process, origin site network, road `local-agent`; every agent credential it holds is bound to that road ([assistant-process.md](assistant-process.md)) | While the assistant package is installed and the node runs |
| Site link | None: sessions arrive as streams on the node's outbound tunnels, one or two, to the paired operator's relays | Management routes only | The routes of the HTTPS listener except `/healthz`, origin remote, road `site-link` ([site-link.md](site-link.md)) | While a link is paired |
| BACnet/IP | UDP 47808 | Field | Drivers and the minimal BACnet device (AIO-8) | When a BACnet/IP network is configured |
| BACnet/SC | None: the node dials the hub | Field or management | The SC driver | When an SC network is configured |
| BACnet/SC integration hub | TCP 443 in `node.json`, console only; 8443 where 443 is the HTTPS listener's on the same interface (after v0.12 First release) | Field only; management, service and remote roles refused | Enrolled peers, such as a BMS, each reaching only the node; the exposure statement lists each enrolment and the networks it routes ([sc-integration-hub.md](sc-integration-hub.md)) | When an SC network that hosts a hub is configured |
| SNMP notifications | UDP 162 | Field only | Traps and informs from the site's configured SNMP devices, each only a hint to poll that device now; replies to informs only to configured devices ([snmp-driver.md](snmp-driver.md)); after the Modbus driver. On a box with one interface it faces management too, as BACnet/IP does | When the node settings file turns the listener on; off by default. The firewall profile follows at that start |

Not opened in the first release: plain HTTP of any kind (no redirect on port 80, which teaches people to type an unencrypted address), a metrics port (health is published as points through the API), a BACnet/SC hub or direct-connect listener, a Haystack server on a port of its own, a Haystack or BACnet server that accepts writes (apart from the Load Control object a person enables, AIO-58), and any Modbus server. The read-only Haystack and Brick view is not a listener: it is a set of read routes on the HTTPS listener, for application principals only, behind the same permission check; on a remote road only an application token whose grant carries the remote flag reaches it (owner, 2026-12-20, AIO-531; [api-agent-interface.md](api-agent-interface.md), “Haystack as an external interface”). SSH belongs to the host, not the node; the install guide says to keep it to the management interface with keys only, or off.

TLS on the HTTPS listener is version 1.3 only by default, with hybrid post-quantum key exchange first; TLS 1.2, with AEAD suites only, is a setting that is off (amended 2026-12-20; [certificates-and-keys.md](certificates-and-keys.md), "One crypto policy"). The request limits are in [api-agent-interface.md](api-agent-interface.md), “How the node serves a request”; the API security pass (AIO-155) tunes them on the bench and settles the lockouts.

The workspace is served under rules the operator workspace note (AIO-175) relies on:

- **Content security policy:** scripts, styles, images, connections and frames only from the node itself; no inline script, no `eval`, no third-party origin; no page of the node lets itself be framed (`frame-ancestors 'none'`), apart from the sealed frame below. HSTS is sent on every response. Two things have a policy of their own: the guide under `/help/` (“The guide's own content security policy”, below) and, from v0.8.1, the sealed frame that draws a page of a PDF. That frame is one static page, not under `/help/`. It is sandboxed, its policy allows no connection, it allows one inline script by its hash and nothing else, and it is the one page that the node's own pages may frame ([operator-workspace.md](operator-workspace.md), “A page of a PDF as the picture”).
- **Opener policy:** every answer outside `/help/` has `Cross-Origin-Opener-Policy: same-origin`, and no answer under `/help/` has it. So the workspace and a page of the guide never hold each other's window, whichever opened the other.
- **Host:** the door's check of `Host` holds on the network listener as it does on the loopback API: a request is served only when its host is one of the names and addresses in the node's certificate (AIO-264). A wildcard name in a site's own certificate counts as every name it covers. A named proxy passes the browser's `Host` on unchanged.
- **Session cookie:** `__Host-` prefixed, `Secure`, `HttpOnly`, `SameSite=Strict`, holding only the opaque session id (AIO-17). The workspace keeps no token in browser storage.
- **Uploads:** images (floor plans, photos) are raster only (PNG, JPEG, WebP, at most 8 MB and 8,000 px a side), and the node decodes each in the limited child process and keeps only the image it wrote itself; SVG and anything else are refused. A PDF (at most 50 MB) is kept as it came, never parsed, and always sent as a download. An upload is one raw `application/octet-stream` body with a stated length, never a form ([file-store.md](file-store.md)).
- **Stop switch reset:** with node administration, behind the Administrator right and a fresh sign-in, never in the header.

### The guide's own content security policy

The guide at `/help/` cannot run under the workspace's policy. Its search is WebAssembly, and its pages carry inline scripts, `style` attributes and `data:` images that its generator writes. So every answer under `/help/`, the not-found page included, has two policies of its own instead, and no answer outside `/help/` ever has them. The table is the first; the second has only the two directives that its row names (design lead with the build lead, 2026-12-22, AIO-362):

| Directive | Value | Why |
| --- | --- | --- |
| `default-src` | `'none'` | What is not named here is refused |
| `script-src` | `'self' 'wasm-unsafe-eval'` and the SHA-256 hash of each inline script | The search needs WebAssembly. The inline scripts set the theme before the first paint and work the menu, the search box and the sidebar |
| `style-src` | `'self'` | Style sheets from the node only |
| `style-src-attr` | `'unsafe-inline'` | Colours of code samples and indents of the page's contents |
| `img-src` | `'self' data:` | Small icons inside the style sheets |
| `font-src` | `'self'` | Fonts |
| `connect-src`, `worker-src` | `'self'` in the first policy, `https://*:*/help/pagefind/` in the second | Together: this node only, and of it the search's own folder only |
| `base-uri`, `form-action`, `frame-ancestors` | `'none'` | Nobody can frame a page, and no page posts a form or moves its own base address |

- **Never `'unsafe-inline'` or `'unsafe-eval'` for scripts.** The guide has the workspace's origin, so a script that runs in it acts with the reader's session. `'wasm-unsafe-eval'` lets WebAssembly compile and does not let text run as JavaScript.
- **No script of the guide can call the API directly,** because the two policies together leave `connect-src` only the search's own folder. Nothing under `/help/pagefind/` redirects, since a browser no longer looks at the path after a redirect. The opener policy above closes the way round it, through a window of the workspace. A script can still make the browser send a GET, as an image or a link does. It cannot read the answer, and a GET changes nothing.
- **The guide has two policies, and a browser enforces both.** The second names the search's folder on any host, the first allows this node only. So the header is the same on every node and holds no host: it works on a name, an IPv4 and an IPv6 address, with a wildcard certificate and behind a proxy. The second also covers `worker-src`, because a worker of the workspace runs under the workspace's policy and could call the API for a guide script.
- **What the guide still shares with the workspace is the browser's storage.** A script of the guide could read or change a person's unsent input and the files that the workspace's service worker keeps. No token and no building data is there. The service worker therefore checks each kept file before it uses it ([operator-workspace.md](operator-workspace.md), “Phone layout for the technician”). A script of the guide could also add an item, which the workspace would send under the person's name. So the workspace treats what it finds there as input from outside: only the four kinds, checked before sending, never a command. It could draw a false sign-in under the node's address and send the password elsewhere. No policy stops either; what stops them is that no foreign script gets into the guide (U5).
- **No page of the guide shows site data.** The guide is fixed when the binary is built and is the same on every node. No text from the site, its devices, its people or its agents gets onto a page of it, and no script of it reads the API. A generated page (the API and settings reference, AIO-359) is made from the repository at build time. A page that needs the site's own values belongs in the workspace. The policies hold this, and two tests catch mistakes: the build step refuses a script that contains `/api/v`, though it misses an address put together from parts, and the browser test fails when a page asks for anything outside `/help/`.
- **One header.** Every answer under `/help/` has these two policies and no other, in one header; every other answer has exactly one. The not-found page and the script of the search's worker have the guide's.
- **The node sends the policies as a header,** because `frame-ancestors` has no effect in a `meta` element. The copy of the guide on GitHub Pages does not get it: that copy has an origin of its own and no session to protect.
- **`/help` redirects to `/help/`.**

**The build step.** A script in `scripts/`, with the HTML parser of Python's standard library, reads every built page, the not-found page included, and writes one file that the binary embeds beside the guide: the SHA-256 hash of each inline script, whatever its `type`, over the text with LF line ends, as a browser counts it. One list serves all pages. The gate and the release build both run it, and nobody keeps the list by hand. It fails, naming the page, on:

- an event handler attribute (`onclick` and its like), a `javascript:` address, or a `<style>` element;
- any `<iframe>`, `<frame>`, `<object>`, `<embed>`, `<audio>`, `<video>`, `<form>`, `<base>` or `<link rel="manifest">`;
- any `<meta http-equiv>` that sets a policy or a refresh;
- a script, style sheet, image, font, preload, prefetch or preconnect whose address is not under `/help/` (a relative one counts from its file), also inside style sheets and `style` attributes; `data:` is allowed for images only;
- a script of the guide, inline or in a file, that contains `/api/v`;
- more than 40 hashes (9 today).

Links that a person follows may go anywhere. An address outside `/help/` has to fail here because the node answers it with the workspace's entry page and no error. An update of the generator then cannot break a page that no browser test opens. AIO-362 turns off the generator's fetching ahead (`prefetch: false` in `guide/astro.config.mjs`): Firefox refuses it under this policy each time the pointer rests on a link, and the policy is not widened for it.

**The tests that AIO-362 owes, in a browser against a node.** AIO-362 brings the repository's first browser job, with Chromium and Firefox. It is a part of its own in `.agents/gate.sh`. It needs the built node with the guide in it, so it runs when the Rust lane or the web lane is on, and `CI OK` waits for it. Playwright is pinned in a lockfile and brings the browsers of its version. The browsers reach the node over HTTPS with the test node's certificate. `docs/testing.md` describes it. The workspace's suite (S4, AIO-412) joins it at v0.5 Watch.

- Every page of the guide and its not-found page load without a violation. A search finds a result on a name, on an IPv4 address and on an IPv6 address.
- The test also rests on a link, opens the narrow menu, changes the theme and copies a code block.
- An inline script that is not in the list does not run. A call of the API from a page of the guide is refused, on a name, on an IPv4 address and on an IPv6 address. Starting a script outside `/help/pagefind/` as a worker is refused.
- Neither the workspace nor the guide can reach the other's window.
- `/` has the workspace's policy and no other, and `/help/` has the guide's two and no other, each in one header.
- Safari: the same by hand, once, the search included, with the result on the issue. `https://*:*` was not tried in WebKit. If Safari does not take it, the form without the scheme (`*:*/help/pagefind/`) worked there.

**Tried on 2026-12-22** on the built guide of 9 pages and a throwaway server. The two policies as they stand here, over HTTPS in one header, in Chromium 160 and Firefox 162: the search works, and a call of the API, a worker of the workspace and the same path on another host are refused, on a name, on an IPv4 address and on an IPv6 address. In both browsers a service worker that checks its files stopped changed ones. In the WebKit of macOS 27.3, over HTTP and without the scheme in the second policy, the search works, and finds nothing without `'wasm-unsafe-eval'`. Under the workspace's policy the search found nothing. Not tried: Safari itself, phones, a real proxy and a real node.

### The network exposure statement

An IT administrator approves a box by what it accepts and what it reaches. The node generates this statement from its live settings (`kelva exposure`, and a read operation in the API), so it never drifts from the box. A blank site prints only the first two rows of the inbound table and an empty outbound table.

| Direction | What | Port | Only when |
| --- | --- | --- | --- |
| In | HTTPS from people, apps and agents; the row says when the read-only Haystack view is on | TCP 443 | Always, management side |
| In | BACnet/IP from field devices | UDP 47808 | A BACnet/IP network is configured, field side |
| Out | BACnet/IP to field devices and routers | UDP 47808 | As above |
| In | SNMP traps and informs from configured devices | UDP 162 | The SNMP notification listener is on, field side |
| Out | SNMP polls to configured devices | UDP 161 | An SNMP network is configured, field side |
| Out | Modbus TCP reads to configured gateways and devices | TCP 502 or as configured | A Modbus network is configured, field side (v0.11.1) |
| Out | BACnet/SC hub, primary and failover | TCP, the hub’s port, usually 443 | An SC network is configured |
| Out | Identity provider | TCP 443 | OpenID Connect is configured |
| Out | Hosts of agent client metadata documents | TCP 443 | Browser sign-in for sponsored agents is on (v0.17; [agent-experience.md](agent-experience.md)) |
| Out | ACME server | TCP 443 | An ACME server is set for a certificate purpose (v0.17; [certificate-tooling.md](certificate-tooling.md)) |
| Out | Time servers | UDP 123, TCP 4460 for NTS | Set in the operating system, not the node |
| Out | Release index on its fixed Pages origin, release files on the fixed release origin | TCP 443 | A person turned update checks on (owner question 8; [releases-and-channels.md](releases-and-channels.md)) |
| Out | Webhook destinations, the mail relay and work item systems | As configured | An alarm route, a notification profile or an integration names them |
| Out | Browser push services | TCP 443 | Web push is on (v0.9; [notifications-escalation.md](notifications-escalation.md)) |
| Out | OpenADR VTN | TCP 443 or as enrolled | An OpenADR program is enrolled in the published demand policy ([demand-response.md](demand-response.md)) |
| Out | Haystack servers, an existing building management system (BMS) | TCP 443 or as configured | A Haystack source is configured |
| Out | Model provider | TCP 443; plain HTTP to a site-network endpoint only while the AI and agents setting allows it ([assistant-process.md](assistant-process.md)) | The assistant package is installed and configured (AI on) |
| Out | Log destinations: OpenTelemetry and syslog servers | TCP 4318, 6514 or as configured; UDP 514 only for plain syslog | An Administrator added a destination; adding or removing one regenerates the firewall profile in the same change ([logging.md](logging.md)) |
| Out | Archive target: the one S3-compatible store the site names, its own or one that somebody else runs for it | TCP 443 or as configured | An Administrator configured an archive target with a bucket; adding, changing or removing it regenerates the firewall profile in the same change. A mounted path is the operating system's mount and has no row of its own ([histories.md](histories.md)) |
| Out | Site link: the relay names on the signed relay list, at most four and all under the domain approved at pairing (UDP and TCP 443), the ACME certificate authority and the Certificate Transparency monitor it uses, and the site's web proxy where one is named | As [site-link.md](site-link.md), “Exposure and the threat model” | A link is paired; a new list that changes a name regenerates the firewall profile before the node dials it |
| Out | DNS | UDP and TCP 53 | Any named destination above |

Every outbound row but the field-transport rows (BACnet and Modbus, and later SNMP), the time servers, DNS and the model provider is served by the egress guard (threat-model.md, F6); the model provider is called by the assistant process, not the node, with the bounds of [assistant-process.md](assistant-process.md): a client registers with it by kind, and these rows are generated from that registry, so a client cannot go out without a row (AIO-825). The identity provider client (AIO-469) and the Haystack client stay in the guard, and like a log destination and the archive target each entry may allow exact private addresses of its own, because an on-site identity provider or BMS is at a private address: never loopback, link-local, the node's own addresses or a field subnet. The guard and its registry are built at v0.4 Serve (AIO-868), where S6 starts against a test kind.

There is no inbound path from the internet, no phone-home and no licence check.

## Certificates

Every private key the node uses is made on the node and never leaves it, except wrapped inside a full bundle. The node holds three kinds of certificate material, each with its own owner.

| Material | Used for | Who issues it | Renewal |
| --- | --- | --- | --- |
| Listener certificate | The HTTPS listener | The node at first boot; later the site’s authority | Shown as a health point; alarm 30 days before expiry |
| BACnet/SC operational certificate | The node’s identity to the hub | The site’s BACnet/SC authority, from the node’s signing request | Same alarm; a new certificate reconnects the network |
| Trust anchors | Checking the identity provider, webhooks, Haystack servers, the SC hub | The operating system’s roots, plus authorities a site adds; a Haystack server may instead be trusted by its key digest (`kd_`, purpose Haystack server, added locally) | Changed through a draft like any configuration |

### The listener certificate

Three ways exist to give the HTTPS listener a certificate a browser accepts.

| Way | Works offline | Warning on a browser or phone | Fits |
| --- | --- | --- | --- |
| Self-signed at first boot | Yes | Yes, on every device, again whenever the certificate changes | Day one only |
| A small authority the node makes for itself, limited by name constraints to the node’s own names and addresses | Yes | Once per device: a person installs the node’s authority from a QR code, then sees none | Sites with no authority of their own; technicians’ phones |
| Issued by the site’s own authority, through a signing request | Yes | None on the site’s managed devices; a personal phone needs the site’s authority installed once | Sites with an IT department |
| ACME, for example Let’s Encrypt, with a DNS challenge | No: needs outbound access and DNS provider credentials | None anywhere | Sites with a public DNS name and outbound access |

Decided 2026-12-19 (owner question 2): at first boot the node makes a small authority of its own, limited by name constraints to its host name and addresses, and issues its listener certificate from it. It prints the authority’s SHA-256 fingerprint beside the setup code on the console and in the journal, and puts it on the recovery sheet, so the first sign-in is safe without trust on first use. The setup page then offers the authority as a download and a QR code. A technician installs it on a phone once (on an iPhone, a profile and then full trust in settings; on Android, a certificate in security settings) and sees no warning after that. This matters because point checkout in v0.6 runs from a technician’s phone over the site network (AIO-176).

The node’s authority signs nothing but the node’s own listener certificate. A site with its own authority replaces it: from the workspace or the `kelva` tool, an administrator asks the node for a signing request, takes it to the site’s authority, and uploads the issued chain. The node checks that the chain matches its key and names, swaps it in without a restart, and audits the change. ACME with `tls-alpn-01` against a server on the site network arrives at v0.17 ([certificate-tooling.md](certificate-tooling.md)); ACME with a DNS challenge follows after the first release, because it adds outbound access and a stored DNS credential.

The node renews its node-issued listener certificate at half its 90-day life (amended 2026-12-20, [certificates-and-keys.md](certificates-and-keys.md)), and re-issues it when an address changes, from the same authority, so devices that trust it see no change. Not checked: that every current browser honours name constraints on an authority installed by hand. Where one does not, the limit is kept by the node, not enforced by the browser.

### The node signing key

At first boot the node also makes a signing key pair, Ed25519 and ML-DSA-65, and signs with both (amended 2026-12-20; [certificates-and-keys.md](certificates-and-keys.md), "Signatures that must last"). Below, "the signing key" means the pair. It signs what the node hands to people and the statements listed in [certificates-and-keys.md](certificates-and-keys.md), “What the node signing pair signs”, the one list. Its public key is on the recovery sheet and in the node’s self-description, and the `kelva` tool checks a signature off the node. It never signs a release or anything the node takes in. It is also the room AIO-17 left for signing audit records for regulated sites.

### What the protocol stacks take

rusty-bacnet builds its BACnet/SC configuration from certificate and key bytes in DER or PEM, as well as from files, and clears the key buffers it is handed (checked at commit f7b6df9). The node passes keys as bytes from its own key store, so no key sits in a file a stack reads. The stack keeps no copy of a certificate after it builds a configuration: a renewal builds a new one, and a renewed node reconnects once its old connection drops. The stack does not check revocation lists, so a site revokes an SC certificate by rotating the authority or letting a short-lived certificate end. The Haystack client’s trust settings are part of its coming refresh (asks already on AIO-60).

## BACnet/SC

BACnet/SC arrives at v0.17 Integrate, after the first release (owner, 2026-12-22; the answer of 2026-12-19 to owner question 3 had it at v0.12). The shape decided then stands, with the node as an SC node that joins a hub the site already runs, primary and failover. The node runs no hub and opens no direct-connect listener then.

**Why at all.** The stack already does the hard part. rusty-bacnet 0.16.0 implements SC nodes, direct connections and a hub over TLS 1.3, with hybrid post-quantum key exchange preferred by default and the standard’s required P-256 profile kept (checked in its README and transport crate). At least one BMS product supports SC as hub or node ([vendor data sheet](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/2022-0005-BACnetSC-Data-Sheet.pdf)), so a site with a BMS can already have a hub for the node to join. Most of the node’s own work is certificate handling, which the listener certificate needs anyway.

**Why a node only.** A hub makes the node part of the site’s network infrastructure: every other SC device depends on it, it needs a listener on the field side, and failover between two hubs becomes the node’s problem. That is the standby-pair question in another form, and it waits with it.

**How it works.**

1. An administrator adds an SC network: the hub’s address and its failover, the site authority’s certificate, and the key exchange policy (default `prefer-hybrid`, as the stack recommends; `classical-only` only for a hub confirmed to mishandle the larger first message).
2. The node makes an SC key and a signing request. A person takes it to the site’s SC authority (for example the certificate tool of its BMS or the site’s own authority) and uploads the issued certificate.
3. The node dials the hub. The session report (key exchange group, TLS version, peer certificate) is shown on the network’s page and kept as a device fact.
4. Before expiry the node raises an alarm and offers a new signing request. A new certificate builds a new configuration and the network reconnects; the binding layer treats the short gap like any link loss (hold, per AIO-7).
5. The SC network waits for a trusted clock before it dials, because certificate checks depend on it.

For sites with no SC authority at all, the `kelva` tool gets an offline authority command that runs on a laptop, never on the node. The bench gets a rusty-bacnet hub so v0.17 can be tested without field hardware. Field adoption of SC is still small; that is working knowledge, not a count.

## Keys and the secrets table

One random data key encrypts the secrets table (AIO-17) and every private key at rest. What matters is how that data key is protected, because the node must restart unattended after a power cut, so no passphrase at boot is possible.

| Option | Protects a copied disk or store | Survives a board swap | Unattended restart |
| --- | --- | --- | --- |
| Sealed to the box’s TPM 2.0 | Yes: the key is useless off the box | No: restore from the bundle | Yes |
| Root-only key file outside the store, on the same disk | Only against a copied store file, not a copied disk | Yes | Yes |
| Passphrase typed at boot | Yes | Yes | No |
| Kept in the store itself | No | Yes | Yes |

Decided 2026-12-19 (owner question 6): seal the data key to the TPM where the box has one, and fall back to a root-only key file in the keys directory where it has none, telling the person which one is in use as a health point. The key file comes first, at v0.4 Serve, with the first secrets and the listener’s own key; the seal follows at v0.11.2 Harden, when a node on a box with a TPM moves its key off the file. The seal is made by the service manager and not by a TPM library in the node: `systemd-creds` encrypts the data key to the TPM and the unit hands it over with `LoadCredentialEncrypted=` (owner, 2026-12-23), as the assistant package gets its secrets ([assistant-process.md](assistant-process.md)). `tss-esapi` needs the TPM 2.0 C libraries of the system for every target that it is built for; a type check for ARM64 without them stopped there. Nobody has tried the other way yet, so AIO-265 tries it first. It settles: who writes the encrypted file, which needs root, when a node moves off its key file, rotates its key, is restored or starts for the first time; what the box shows when the service manager cannot open it, since the node then does not start and no health point can say why; how the node knows which form is in use; and how a rotation survives a crash between the file and the table. The install guide recommends full-disk encryption for the fallback case. The reference hardware (AIO-21) should be chosen with a TPM.

In every case a copy of the data key travels inside each full bundle, wrapped to the site recovery key, which is how a restore to a new box works (decided in AIO-17). The `kelva keys rotate` command makes a new data key and re-encrypts the table in one transaction.

What this does not protect against, stated plainly: anyone with root on the running node can read the secrets. That is true of every product that restarts on its own.

## Signed updates and the update path

The node installs only a release whose signed metadata checks out against the root of trust it shipped with, online or from a file. Since 2026-12-20 the node updater, not the node, does the checking that counts, the unpacking, the bundle, the conversion, the switch and the return; the node finds releases, drains agents and shows the person each result. The steps below say what happens; [`node-updater.md`](node-updater.md) says how, with the request grammar, the crash-safe state record and the return. It proves the release on the box while the old build keeps controlling, switches at one moment, and watches the new build for 15 minutes before calling the update done.

### What is signed, and how

Each release is signed in CI with Sigstore’s keyless signing (decided 2026-12-19, owner question 4). The release workflow in the Kelva repository proves its identity to Sigstore with GitHub’s OIDC token and receives a short-lived certificate naming that repository, workflow and tag. It signs the release manifest, which lists every file of the release with its hash, size and version, and names the lowest updater version that may install it, and the signature is recorded in Sigstore’s public transparency log. No long-lived signing key exists to guard or lose.

The node checks a release with no network call. It ships Sigstore’s trusted root in its package and requires three things of the manifest’s signature bundle: a certificate that chains to that root and was issued to the Kelva release workflow running on a release tag of the Kelva repository; the transparency log’s inclusion proof, carried inside the bundle; and file hashes that match. It also refuses any release older than the one installed, which takes the place of the replay protection a TUF repository would give. `kelva release fetch` on any connected machine ([releases-and-channels.md](releases-and-channels.md)) writes one file holding the release and its bundle, and the node checks it exactly as it checks a download.

Each release also carries build provenance from the same workflow, signed the same way, so a reviewer can check which commit produced a file.

### Who signs

With keyless signing the release workflow is the root of trust, so the design protects that workflow and plans for what Sigstore changes on its own side.

| Concern | How it is met |
| --- | --- |
| A stolen CI token or a changed workflow could sign a release | The release workflow runs only from a protected release tag, in a protected environment that needs the owner’s approval. The repository requires branch protection and passkeys or two-factor sign-in. The node accepts only that repository and workflow name |
| Sigstore rotates its own roots | Each update file carries Sigstore's TUF metadata, and the updater walks the root chain offline from the TUF root the package ships, so a log rotation needs no visit ([releases-and-channels.md](releases-and-channels.md)). Only when that chain does not hold does the node say so by name, and a person installs a newer package |
| The transparency log is public | Each signature names the repository and workflow in a public log. Signed releases begin once the repository is public, because the log shows its name |
| Replayed old releases, frozen mirrors | The node refuses a version older than its own; the update check compares with the newest release the server lists |
| A site that wants the last word | A site approval key is not in the first release. It can be added later without changing how releases are signed |

Driver plugins ([driver-plugins.md](driver-plugins.md), AIO-8) will be signed the same way when they arrive, with each publisher’s workflow identity checked against a list the site approves. A site’s Administrator may also accept a private publisher’s own key; its plugins are shown as not reviewed by Kelva and only read at first (owner, 2026-12-23). Not checked: offline verification of a Sigstore bundle with the `sigstore` crate (0.16.0) was not tried.

### The update path

1. **Find.** A person uploads an offline file, or the node’s update check (off by default, owner question 8) reports a new release. Nothing installs by itself unless an Administrator turned on apply automatically and set the update window, both box settings of the Platform group.
2. **Verify and stage.** The node may check first to show the person, but only the updater’s check counts: the Sigstore bundle against the shipped trusted root and the release workflow’s identity, the file hashes and the no-older-version rule, then unpacking into `/var/lib/kelva/builds/<version>/`.
3. **Preflight (decided, AIO-17).** The updater starts the new build in check mode, as the `kelva` user and sandboxed, beside the running one, and keeps its own record of the result: pin set, store and history conversion on a copy (the check only; the switch converts afresh), node settings check, and requalification of every deployment (AIO-64 answers). Result per deployment: same, changed, or cannot load. It also lists what each built-in role gains and loses ([configuration-identity.md](configuration-identity.md), “Built-in roles”).
4. **Report.** A person reads the result and chooses to continue. An unattended update whose preflight is not all “same”, by a deployment or by a built-in role, is not applied; the node raises a node alarm and waits (AIO-64 answers).
5. **Bundle.** A configuration bundle is taken (decided). Since 2026-12-20 the updater takes it at the switch (step 7), of the stopped store, so it holds every record written before the stop.
6. **Drain agents.** New agent claims are refused, and existing agent leases are allowed to run out, for at most 60 minutes. Whatever is left is then ended the way the agent stop switch ends claims, for this update only; agents resume after the health window with no administrator reset (decided 2026-12-19, owner question 9). People’s claims, schedules and sequences are not drained: planned restarts keep them (decided).
7. **Switch.** The updater asks the node to stop for an update, which keeps claims; takes the bundle; has the new build convert a fresh copy of the stopped store; keeps the old store as the pre-update copy; moves the links; and starts the new build.
8. **Boot sweep and start-up grace.** Every claim is checked against its device (decided). A claim of an active deployment is then held, neither released nor rewritten, until its instance has warmed and produced its first accepted output, or until the start-up grace is over, which is bounded by the deployment’s warming limit and begins when its network opens ([configuration-identity.md](configuration-identity.md), “A second node of the site”). Equal output: the claim continues with no device write, unless the check found nothing of it on the device; then the value is written ([command-authority.md](command-authority.md), “What a start does with each claim”). Different output: a normal write. No output in time: the lease lapses as it would on any failure. This closes the gap where a warming sequence released and rewrote the same value.
9. **Health window, 15 minutes.** The updater watches the start log and the node’s readiness. The new build must keep its watchdog, open the store, bring every driver network back to its pre-update link state, bring every deployment back to its pre-update state or the state requalification gave it, answer the API, and hold a trusted clock. Publishing configuration is paused during the window, but for an act that only lowers access and the undoing of a change that nobody confirmed ([node-updater.md](node-updater.md), “Ending access while an update is on its way”).
10. **Commit or return.** Healthy: the update is recorded and the build two versions back is deleted. Unhealthy: the updater returns the node to the previous build and the pre-update store copy, records the failed version so no unattended update installs it again, raises a node alarm, and starts that build. Claims the failed build placed are released by it when it can still stop; when it crashed, or a device did not answer, the build that comes back releases them, from a list that the failed build's store gives, with a High node alarm ([`node-updater.md`](node-updater.md), "The claims of the replaced store"; design lead, 2026-12-26). A value whose origin nobody knows stays an orphan and is never released by itself. The build then starts with its own requalification records, which are still valid because that store was never touched (decided 2026-12-19, owner question 5). Audit and journal records written during the window are exported to a file, and one record naming that file and its hash is appended to the restored chain, so no audit record is lost.

After the window, going back is the updater's `rollback`: it activates `previous` with the pre-update store, both kept until the next update is staged, as a planned shutdown with automation stopped at start. Once they are gone, going back is a restore of a bundle with the running build (decided in AIO-17). No older build is ever installed. A rollback runs `previous` on the store that build already qualified, and a restore runs the shared preflight, including requalification, which closes the review’s gap about rolling back to an older engine.

Scheduled updates need the update window, a box setting in the Platform group ([releases-and-channels.md](releases-and-channels.md), “Policy settings”). The node never starts an update during a demand response event, while a stop switch is tripped, while a person holds an Emergency claim, or while a reachability change waits for its confirmation ([node-updater.md](node-updater.md)).

### The node updater

Decided 2026-12-20 (owner question 10). `kelva-updater` is the one part of Kelva outside the node process besides the parser child and, if a loader ships, the runners of driver plugins: a package-owned binary with its own oneshot unit, root with no capabilities, no listener, no network, no accounts and no key: no TLS key, not the data key, not the node signing pair, not the ACME account key and not the site-link key. It alone writes installed builds, moves the `current` and `previous` links, orchestrates the store swap of an update, a return and a restore, and writes the node unit's settings drop-in. Every step on node data runs as `kelva`, never as root. The node asks through a small request file whose grammar names no path; the updater acts only on its own root-only record of what it checked. It is not a second administration interface, a supervisor of parts, a fleet agent, or a way to change host settings. The design, its crash safety and its seam with restricted start are in [`node-updater.md`](node-updater.md).

### The update check

An update check tells the update server that a node exists at that address. Decided 2026-12-19 (owner question 8): the setup page asks the question once, with the answer defaulting to off; the node sends nothing until a person says yes. When on, the check fetches only signed metadata, the release index of [releases-and-channels.md](releases-and-channels.md), sends no identifier, and runs at most once a day. There is no telemetry of any other kind, on or off.

## Health, logs and the support bundle

The node reports on itself through the same machinery it uses for a building: health values are points in the latest-value table (AIO-1303, v0.3.1), kept in history from v0.5, and node alarms are posted conditions (AIO-90, v0.5). Until then each is a node condition, which opens and clears by the rules below the table. A row comes with the release that builds its source, and nothing is shown for one that is not built: a watchdog restart needs the record of how a run ended (AIO-541, v0.6). An operator sees a sick node the way they see a sick air handler, and an agent reads it through the same API.

| Area | Points | Node alarm by default |
| --- | --- | --- |
| Process | Uptime, restarts in 24 h, watchdog restarts, build version | Any watchdog restart; three starts of any kind within an hour, since a restart loop hides faults (performance budget, finding 5) |
| Resources | CPU, resident memory, free disk for store and history, store, history and file store size; flash life (the eMMC life estimates and pre-end-of-life flag from the kernel’s `life_time` and `pre_eol_info` attributes, as they were at the last boot of the box, or an NVMe drive’s percentage used, unknown until AIO-1101 settles who may read it) and bytes written a day per writer (performance budget, finding 6) | Free disk under 10 %, until it is 12 % again; flash at its pre-end-of-life warning or with its estimated life used up; the file store at 80 % of its limit, a stored file missing or changed, and files not on this box after a restore, as one alarm with a count (Medium, [file-store.md](file-store.md)); a memory limit that is set and not in force, and resident memory over the `MemoryHigh` figure (both Medium, “The service unit”) |
| Runtime | Load per scan thread, overruns, shed instances (AIO-7) | Any active sequence shed (cannot happen by decision, so it means a defect) |
| Parts | Per part: state, restarts in 24 h, last cause, heartbeat age, queue depth and drops; how late each runtime runs (AIO-537) | A service parked (High); the API failing more often than the restart limit of a service allows (High); a service runtime that is frozen, or from v0.4 on given up (High); a restricted start (High); a service over its daily restarts or the store lock guard tripped (Medium) |
| Drivers | Link state per network, request error rate, subscriptions in use | Network down (already in AIO-8 and AIO-10) |
| Clock | Sync state, estimated offset, trusted or not (AIO-83); on a virtual machine, proven or not | Clock untrusted; a virtual machine without the clock profile (High, AIO-405) |
| Certificates | Days to expiry, per certificate | Under 30 days |
| Backup | Age of the last bundle, its result | No bundle in 7 days |
| Update | Installed version, waiting update, last preflight result | An update waiting for a person |
| Updater | The updater's state, its last result and when, the package's updater version | A request with no result within its time bound; a refused or abandoned update; a return |
| Keys | Where the data key is held (TPM or file) | None; shown on the posture view |
| Audit | Chain head, age of the newest chain head that left the box (threat-model.md, F10) | None by default |

**How a node condition opens and clears** (AIO-266 builds this, AIO-1304 connects the first sources; both v0.3.1; design lead, 2026-12-27). A source says one of four things: the cause is there, it is not there, this is not known, or what the condition is about no longer exists. What is open is held in memory and shown from there. The store has a row for each open condition, written in one change with its journal entry.

| State | The cause is there | The cause is not there | Not known | What it is about no longer exists |
| --- | --- | --- | --- | --- |
| Not open | Opens at once: list, log, then row and entry | Nothing | Nothing, and the list shows it as not known, never as clean | Nothing |
| Open | Nothing, but the evidence follows | Clears once the cause has been gone for 10 minutes without a break; until then the list says since when it is gone. List, log, then the row goes and the entry comes | Stays open, and the 10 minutes begin again | Clears at once. The entry says that nobody looks at it any more, not that the cause is gone |
| Open in the store at a start | Stays open, with its first time | Clears as above, with the 10 minutes counted from the start | Stays open, with its first time | Clears at once, as above |

- **Who answers.** The register names one source for each condition, which answers for the open ones after a start too. A source that is silent, or whose part ended or is parked, says “not known”. A certificate that was removed, and a condition that this version of the node does not have, no longer exist.
- **“Stands until”** in this and other notes says when the cause of a condition ends. The condition itself clears 10 minutes later, by the boot clock, and the list says meanwhile since when the cause is gone.
- **The store never holds a condition up.** While it takes no change, a condition opens and clears in memory and in the log. Its entries follow in their order. For each condition one opening and one clearing wait at most; when there are more, the oldest pair becomes a count in the next entry. A condition that opened and was lost with the process before the store took it opens again with a new time.
- **Ten minutes without the cause** keep one that comes and goes from filling the journal: a cause that flaps every 30 s for a day gives one entry instead of 2,880, and no cause that comes and goes can give more than 288 a day. A thing that is taken away and put back is a person's act and not held to that. A condition with two limits says so in its own row, such as free disk, which opens under 10 % and clears at 12 %.
- **An event is no state.** A condition for something that happened, such as a tripped guard, says how long it stands.
- Tried in a program over all 360 states that one condition reaches, with a store that closes and a start at any step: it is never open twice nor missing while its cause is known, and the list, the row and the last entry agree whenever the store is open. A second program went through the 66,052 states of two conditions at once, with sources that do not know and things that go away: none is told as over while its source does not know, none stays for good, and neither moves the other.

**The daily check of the node store** (AIO-448 and AIO-1269; v0.3.1, moved from v0.2 by the owner, 2026-12-26 and 2026-12-27) runs at 03:30 in the site's time zone, a time that is a setting from v0.4. On a day when the clocks change it follows the rule for a time of day in a setting ([units-locale-time.md](units-locale-time.md), “Daylight saving gaps and overlaps”).

- **When it is due** (design lead, 2026-12-24 and 2026-12-27): when the last 03:30 is later than the beginning of the last run, when there was no run yet, when the last run began in the future by the clock of now, or when the clock is not trusted. The last two cases are boxes whose clock starts in the past. One without a battery begins at the same date after each boot, so its last run is neither before the last 03:30 nor in the future: in a trial it was not checked once in 30 days. A run begins no sooner than 10 minutes after a start. It also keeps a distance of 12 hours to the beginning of the last one:
  - **With a trusted clock** these are 12 hours of the boot clock, and count only within one boot of the machine, whichever start of the node that was.
  - **With one that is not trusted** they are 12 hours in which the node ran, added up over all boots. The node adds them to the row of the last run every 10 minutes, and only while the clock is not trusted. Without that sum, a check that brings the machine down would be begun again 10 minutes after every boot: in a model that was 3,323 runs in 30 days, against 60 with it. A box without a clock that is on for only an hour a day is therefore checked about every 14 days, one that is on for 7 hours at most every 2 days. A box that is never on for 10 minutes at a time is never checked.
- **A run that was cut off.** The beginning of a run, and the turn of the part that it begins with, are stored before anything is read, so a run that the end of the node cut off is not begun again at every start. A run with a beginning and no end was cut off in that way, and the entry of the next one says so. The condition “not checked whole for more than 7 days”, below, is worked out when a run begins too, and is raised at once when the last two runs have no end. Otherwise a check that always takes the machine down would never be told.
- **It checks the whole file at once** (design lead, 2026-12-26), with SQLite's integrity check and no table named. A check table by table never sees a page that two tables share, or one that is in a table and in the free list, and later writes destroy such a table (tried, 3.55). The quick check of SQLite passes over an index entry that does not fit its row. Only when the check of the file does not say a clean “ok” is each table checked alone, to name the damaged ones, because SQLite ends after 100 messages or at a page that it cannot read. What no table confirms is a finding of the file.
- **Its connection is opened to write and held by `query_only`.** SQLite does not read the `CHECK` rules of a file that is opened to read only, so a row that breaks one would pass. The connection never asks for a checkpoint, which `query_only` does not refuse.
- **A run has parts, in this order:** SQLite's check, which is that of the file and, if it is needed, that of the tables one by one, the journal last; the walk over the journal's chain (AIO-1117); and a walk over every site revision and its parts (AIO-1270; [configuration-identity.md](configuration-identity.md), “Site revisions”) together with the ids that one crate keeps for another, which are collected before that walk and decided at its end (AIO-1271; [data-and-service-patterns.md](data-and-service-patterns.md), “References across crates”). SQLite's check cannot see that a stored text was changed; the two walks can.
- **Each part gets its turn** (design lead, 2026-12-26). A run begins with the part whose last turn was in the oldest run, or that had none yet. A part had its turn in a run that began with it, or in which it was whole. The order above decides between equals, and the others follow by the same rule. The turn is the number of a run and no time. So on a slow box, where one part takes all the time of a run or never ends in it, and on a store whose check brings the node down each time, the others are looked at on the days after.
- **All parts together have 5 minutes,** a constant until box settings are stored (AIO-553). Nothing that was cut off goes on the next day. Nine tenths of the time go to the journal, which cannot be cut, so a place to go on from would save nothing. 3 GB took 36 s on a fast laptop, and no box of the edge class is measured yet. A stop of the node ends the run as well.
- **It gives way to a long log.** SQLite checks a file in one statement, and while that reads, no checkpoint can bring the store's log to its end ([data-and-service-patterns.md](data-and-service-patterns.md), “One writer per crate, short transactions”). So SQLite's check ends when the log has 10,000 pages, and does not begin while it has. The run goes on with the next part. The walks read in steps of at most 50 ms, hold nothing back and take no notice of the log.
- **When a part is whole.** SQLite's check is whole when SQLite has ended by itself and, if it did not say “ok”, every table was asked. A walk is whole when it came to its end. The number of findings does not matter for it.
- **What is stored** for each part: when the first run began that had it on its list, also when the part itself did not begin; when its last run began, when it was last whole, how the last run ended, its last turn, and 100 findings at most. Past 100 the oldest go first, but one of each table that has any stays. The breaks of the chain have a table of their own.
- **What was found is stored at once** (design lead, 2026-12-26): with one journal entry, in one change, when the part ends and before the next one begins. What the check of the file has found is stored before the tables are asked one by one. The entry names every damaged table and as many findings as fit. The condition and the line in the log begin with the finding, also when the store cannot take it. It is then tried again when the next part ends and at the end of the run. The run has an entry of its own at its end: its parts in the order in which they ran, how each ended, and what still stands. “Not checked whole for lack of time” is said there and in the log.
- **Only a whole run of a part takes findings away:** those of that part which stood when the part began, and no newer one. A finding that is made again counts as a new one, so a run never takes away what it has found itself. The finding of an id that is still open stays too, because nobody could look whether the damage is gone. One that was cut off adds its own, so damage that was seen is never passed over.

These conditions come of it:

- **“Node store damaged” (High) is one condition for each file.** It stands until no part has a finding of the store any more. These are what SQLite's check names, what an append to the journal sees ([data-and-service-patterns.md](data-and-service-patterns.md), “One journal envelope”), which belongs to SQLite's check, an id that leads nowhere, and an error of the store that ended any part, which belongs to that part. Such an error is one that the disk gives while it reads, or a page that SQLite calls malformed. A busy store, a lack of memory and an interrupt are none: they only leave the part not whole. A bundle from before the damage is the remedy. While it stands, each day's entry names the damage again, so damage that stays for good never hides the next.
- **“Journal chain broken” (High)** ends when a whole walk has found only breaks that are known already, none that grew and no new loss at the end, because nothing mends one ([data-and-service-patterns.md](data-and-service-patterns.md), “One journal envelope”).
- **A damaged part of the head revision (High)** names the section and the part. Every subsystem keeps running what it has, but may not get it back after a restart. A person publishes new content for that part, or restores a bundle. Which revision is the head is asked anew in each run and at each publish.
- **Damage that only an older revision has (Medium):** nothing that runs depends on it, but that revision can no longer be read or gone back to, and only a restore brings it back. A published draft that was altered raises it too, and is named as a draft. This condition and the one before it each end with a whole walk that no longer finds what they name, and that of the head also with a publish that leaves the damaged part behind. What is still damaged then belongs to an older revision.
- **Not checked whole for more than 7 days (Medium)** names the part and says why its last run ended early. It counts for each part from its last whole run, or, where there is none, from the beginning of the first run that had this part on its list, also when the part itself did not begin. It is worked out when a run ends, and 24 hours after a start by the boot clock if none has ended since. A time in the future counts as more than 7 days ago. Nothing was found, so it is never told as damage (AIO-1304).

History has a daily check of its own after it (AIO-1041): SQLite's integrity check on the history SQLite file, then a thirtieth of the bytes of all sealed files, read at 20 MB/s at most against their digests, those read longest ago first, so each is read within about 30 days. A failure raises a Medium node alarm, as does a sealed file that the history file does not list or a listed one that is missing: no control depends on them, and nothing is deleted ([histories.md](histories.md), “Sealed files”).

A **security posture view** (the Security page, under Site node in Engineering, [operator-workspace.md](operator-workspace.md), “The Security page”; owner, 2026-12-21) lists what an IT reviewer asks about: open listeners, which certificate is in use, whether the data key is sealed, people without a second factor where their role requires one, outside-party grants ending in 14 days, agents and their sponsors (marked when the sponsor is past the provider sign-in limit), whether an owner administrator can sign in with a password alone, update check on or off, the last bundle.

### Logs

Structured logs go to the node's log store, with warnings and worse also in the system journal. They are for diagnosis, not the audit trail; the log store's limits are settings, and [logging.md](logging.md) has the record, the tuning and the destinations. Secrets, tokens, passwords, keys and session cookies are never logged: they live in types whose printed form is redacted, so a stray debug line cannot leak one. Text that came from field devices is marked as untrusted in log fields too.

### The support bundle

An administrator can make a support bundle from the workspace or the `kelva` tool. It holds the node’s self-description (AIO-17), 7 days of health points and logs, the configuration with every secret and every `note` of the node file removed, people’s and tenants’ names replaced by their ids, tenants’ external references removed, and a manifest of what was removed. Device addresses can be hashed on request. It holds no history samples unless the person adds them. The node never sends it anywhere: the person reviews the file and sends it.

## Time

The operating system keeps the clock; the node reads how well it is kept. The install guide configures chrony with `rtcsync`, and with NTS (authenticated time) where the site’s source offers it, and the site’s own time servers otherwise. The node never sets the system clock itself.

The node reads the kernel’s sync state and error estimate into clock trust (AIO-83): trusted when synchronised within a bound, or lately enough in the same boot, or when a battery-backed clock set the time and its chip still agrees ([units-locale-time.md](units-locale-time.md), “Clock trust and steps”); untrusted otherwise. The gate keeps the newest reading of both clocks that it took while the clock was synchronised, so that a loss of time can be confirmed when trust comes back. Boards with no battery-backed clock start untrusted until the first sync, so schedules hold and then release as decided (AIO-56), and the BACnet/SC network waits before it dials. Frames run on the monotonic clock regardless (AIO-7). A step of the clock or a change of time source is an audit record (AIO-17). On a virtual machine the install profile also gives chrony a time reference from the host, and without it the node refuses automation writes: the runtime host note, “Late and missed frames”, has the rule (AIO-405, AIO-406). Serving time to field devices stays opt-in per device (decided).

## Sign-in when the identity provider is down

A node session is the node’s own record, so a provider outage does not end sessions already open; they run to their idle and absolute limits. The question is who can start a new one.

| Option | Who can sign in during an outage | Cost |
| --- | --- | --- |
| A: Linked local credential, opt-in per person; at least one local administrator always | Anyone who set up a local password and second factor on their own account, plus the local administrators | People keep a second credential; the audit trail still names one person |
| B: Local break-glass administrator only | Only the local administrator account | An operator on night shift cannot acknowledge an alarm until someone with the break-glass sheet arrives |
| C: Cache provider credentials on the node | Everyone | OpenID Connect gives the node no password to cache; it would mean storing tokens long past their life |

Decided 2026-12-19 (owner question 7): A. A person signed in through the provider may add a local password and second factor to the same account, which keeps one id in the audit trail. A site may require it for roles that must work through an outage, typically Operator. The node refuses any act that would leave no local Administrator who can sign in ([settings-and-rights.md](settings-and-rights.md), “Ending access”). Local sign-in works whether the provider is up or down, so the fallback is exercised every day, not only in a crisis.

Amended 2026-12-21 (owner; AIO-269, AIO-469): a linked local password works only within 30 days of that person's last sign-in through the provider, so it does not outlive a job. It covers an outage only for the days that are left, since the count runs from that sign-in and not from the start of the outage; the node warns from 7 days before. The last local Administrator is an account with no link, is never subject to the limit, and on an owner-held site is one of the owner's administrators ([configuration-identity.md](configuration-identity.md), “When a person is disabled at the provider”).

## Audit trail retention and readers

The audit trail is kept for the life of the node with no automatic deletion, the same rule as history (AIO-55). Its size is a health point. An administrator may prune records older than a chosen date only after exporting them with the chain intact; the pruning is itself an audit record, and the chain continues from a record that names the export’s head. Readers: the Read audit right, held by the roles the rights register names. Every person may also read the records that name them.

## Occupant data and privacy

The node holds as little personal data as it can. Occupants have no accounts (decided); an occupant request carries the tenant app’s id, an opaque requester reference the app supplies, the space, the request and the time. The reference is kept 13 months, on the request only, and is then blanked; it never enters the audit trail (owner, 2026-12-21, AIO-270), an event or a log. A bundle made before then holds it until the bundle is deleted. A comfort call an app reports holds the reference under the same rules, and words that staff type for a caller are blanked after their retention, 1 year by default ([occupant-services.md](occupant-services.md)). The rest of the request stays, for the after-hours use records ([after-hours-requests.md](after-hours-requests.md)). A use record holds the place, the tenant and the hours, and never the reference ([schedules-calendars.md](schedules-calendars.md), “After-hours use records”). A tenant’s name can be a person’s name and is treated as personal; [site-model.md](site-model.md), “Tenants”, says how it is erased. Occupancy (FS-33, Next) is counts per space, never a person’s track; badge or camera identities never enter the node. Staff accounts hold a name, an email address and sign-in records. A request to erase a person removes their account details; the audit trail keeps their id and the name recorded at the time, because the trail cannot be edited and records who did what to the equipment. The site’s privacy notice should say so; this note is not legal advice.

## Security target, bill of materials and update policy

### Design target

The node is designed against IEC 62443-4-2 at security level 2 for a software component and host device: the level meant for an attacker who acts on purpose but has no special tools or knowledge of the system. The development practices of IEC 62443-4-1 map onto what the repository already does (a design note before build, a gate, dependency policy, tests for hostile input) plus a vulnerability policy and a security review before each release (AIO-155). No certification is claimed. The 21 CFR Part 11 hooks are the audit trail, fresh sign-in with a stated reason on promote and publish, and room for record signing (all from AIO-17); nothing more is built for it now.

| Threat | Main controls |
| --- | --- |
| Someone on the management network | TLS only, no default password, lockout, fresh sign-in for authority changes, two listeners |
| Someone on the field network | BACnet/IP has no authentication and the node cannot add it. The node treats field data as untrusted text, never takes a command from it, and offers BACnet/SC where the site has it |
| A stolen disk or store copy | Data key sealed to the TPM; secrets and keys encrypted at rest |
| A malicious or tampered update | Keyless signature bound to the protected release workflow; no older version accepted |
| A leaked agent or application token | Expiry, revocation, sponsor cap, the agent stop switch (AIO-17, AIO-18) |
| An insider | One audit trail with a hash chain, its head sent off the box, no hidden administrator |
| A poisoned dependency | Locked dependencies, cargo-deny in the gate, an ageing period for new versions, the bill of materials |

### Bill of materials

Each release ships one CycloneDX bill of materials covering the Rust crates (from `cargo-cyclonedx`) and the web workspace’s npm packages, listed in the signed release manifest. The dependency list is also embedded in the binary (`cargo-auditable`), so a scanner can read it from an installed box. The running node serves its own bill of materials through the API, so a reviewer gets the one for the build in front of them. Vulnerability exploitability statements (VEX) come later.

### Dependency and security update policy

- Dependencies are locked, checked by cargo-deny and advisories in the gate, and new versions wait an ageing period before adoption, as rusty-bacnet already does.
- A vulnerability is reported through a security policy file in the repository and published as a GitHub security advisory with the affected versions, and as a CSAF file a tool can read ([releases-and-channels.md](releases-and-channels.md), “Security advisories a tool can read”).
- Until 1.0 only the latest release is supported, and beside it v0.5.2 until v0.12 is released (owner, 2026-12-24). A security fix is a patch release, delivered through the same signed path. A patch of v0.5.2 comes from its own branch and, like v0.5.2, is not signed.
- The EU Cyber Resilience Act’s reporting obligations have applied since 11 September 2026 and its main obligations apply from 11 December 2027 ([Commission page](https://digital-strategy.ec.europa.eu/en/factpages/cyber-resilience-act-implementation)). Free software not monetised is outside it, but paid services around a product may change that ([open-source page](https://digital-strategy.ec.europa.eu/en/policies/cra-open-source)). The policy above is built to meet the Act’s duties for handling vulnerabilities, whatever role applies.

## Decommissioning and the standby pair

### Decommissioning a node

`kelva-node decommission` runs at the console with an administrator’s fresh sign-in. In order, it:

1. Takes a final full bundle for the owner.
2. Releases every claim still the node’s own, using the release-only-if-ours rule (AIO-15), and lists any slot it could not read.
3. Ends every session and token and disconnects every network.
4. Destroys the data key (deletes the key file, or every copy of the encrypted credential; as far as we know the TPM holds no object of its own for it, which AIO-265 checks, with the root step that this needs), which leaves the store and keys unreadable, then deletes the store, history and keys.
5. Writes a decommission record with the final audit head and the bundle’s digest, for the owner to keep.

Moving a site to new hardware is a restore of kind replace (decided), followed by decommissioning the old box. Revoking the old box’s certificates at the site’s authority is a step in the guide, since the node cannot do it.

### Standby pair

A standby pair is left for after the first release. Two nodes that can both write BACnet priority slots need fencing so that only one commands at a time, and BACnet slots do not expire on their own (AIO-15). Getting that wrong is worse than a short outage. Until then the answer is a cold spare restored from the latest bundle, with the restore time measured on the reference hardware and stated in the install guide.

## With AI off and with AI on

Nothing in this note needs an agent, and agents gain no path a person lacks.

| Task | AI off | AI on |
| --- | --- | --- |
| Exposure | No MCP route, no model provider in the statement; no assistant package unless the box opted in, and then the assistant is parked and makes no model call | `/mcp` on the HTTPS listener; the model provider appears in the statement |
| Updates | A person reads the preflight and continues | Agent claims drain for at most 60 minutes first. Agents cannot start, approve or cancel an update |
| Certificates and keys | People with Administer access | Agents cannot read, make or change certificates, keys or secrets |
| Health | Points, node alarms, posture view | An agent may read and summarise them and propose a fix as a draft |
| Support bundle | Made by an administrator | Not available to agents |
| Decommissioning | Console only | Not available to agents |

## What this asks of the engine, library, ontology and drivers

Nothing new needs filing now.

| Where | Relied on | State |
| --- | --- | --- |
| Engine | Artefacts accepted only by the engine version that wrote them; `oce_api::ENGINE_VERSION` | Present; the reason every engine change runs requalification |
| Library | Its `ENGINE_PIN` and exported pins, so a build refuses a mixed set | Present (AIO-75) |
| rusty-bacnet | SC node, failover hub, key exchange policy, session report, configuration from key bytes | Present at f7b6df9 (0.16.0). No revocation checking; a short certificate life covers it |
| rusty-bacnet | A hub for the bench | Present; used by the Simulation bench, not by the node |
| rusty-haystack client | Nothing of its own once the node supplies the HTTP client ([driver-binding.md](driver-binding.md)): the node then checks the server’s certificate itself, by its anchors or its key digest | The earlier ask, trust anchors and fingerprint pinning given as bytes, stands only if that change does not come |
| Ontology | None | None |

## Owner decisions needed

Nine questions, brought one at a time as decision cards in this order: listeners, certificate and BACnet/SC first, because v0.4 first boot and v0.6 people-writes depend on them. Each answer is recorded on AIO-177 and in this table.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Where does the HTTPS listener open on a box with a management and a field interface? | Management only; BACnet only on field; one interface takes both roles | Decided 2026-12-19, as recommended |
| 2 | How does the listener get its certificate? | Issued at first boot by a name-constrained authority the node makes for itself, fingerprint beside the setup code, trusted on a phone once by QR code; the site’s own authority may replace it; ACME later | Decided 2026-12-19, as recommended; ACME on the site network moved to v0.12, then on 2026-12-22 to v0.17, by [certificate-tooling.md](certificate-tooling.md) (2026-12-20) |
| 3 | Is BACnet/SC in the first release? | Yes, at v0.12, as a node joining the site’s hub; no hub or direct listener in v1 | Decided 2026-12-19, as recommended; moved to v0.17 (owner, 2026-12-22) |
| 4 | Who holds the update signing keys? | The maintainers, TUF root offline on two hardware keys; an optional site approval key | Decided 2026-12-19: keyless signing in CI with Sigstore. Not as recommended |
| 5 | Does a failed update return to the previous build by itself? | Yes, only inside the 15-minute health window, to the untouched pre-update store; after that, a person restores | Decided 2026-12-19, as recommended |
| 6 | What protects the key of the secrets table? | Sealed to the TPM where present, else a root-only key file; no boot passphrase | Decided 2026-12-19, as recommended |
| 7 | Who can sign in when the identity provider is down? | Open sessions continue; people with a linked local credential; at least one local administrator always | Decided 2026-12-19, as recommended |
| 8 | Does the node check for updates by default? | No: asked at setup, default off; no telemetry ever | Decided 2026-12-19, as recommended |
| 9 | How long does an update wait for agent leases? | At most 60 minutes, refusing new agent claims meanwhile; the rest ended for the update only; no reset needed after | Decided 2026-12-19, as recommended |
| 10 | Does a separate node updater (own unit, no listener) own installs, the switch, the health-window return and the restore swap? | Yes | Decided 2026-12-20, as recommended |
| 11 | One identity system and no separate host administration listener, with the risky host-level acts at the console? | Yes | Decided 2026-12-20, as recommended |
| 12 | Do IP addresses, time servers and SSH stay with the host in v1, shown but not changed by the node? | Yes; revisit with the reference hardware | Decided 2026-12-20, as recommended |
| 13 | May the updater also write the node unit's limits drop-in, shipping that part first in v0.4? | Yes | Decided 2026-12-20, as recommended (AIO-571) |

## Options rejected

| Option | Why not |
| --- | --- |
| An appliance image with A/B partitions as the only package | It ties the node to one board and one operating system and the package has to run on any box that meets a class floor. It stays an option for the reference hardware later |
| Containers for production | Broadcast, interface roles and the watchdog need host networking and systemd |
| Plain HTTP, or a redirect on port 80 | Teaches people to type an unencrypted address; nothing needs it |
| Trust on first use for the setup page | The setup code and the printed fingerprint already prove presence at the box |
| The node as a certificate authority for other devices | Puts the authority on the box an attacker targets first; sites with security reviews already run one. Its own name-constrained authority signs only its listener certificate |
| The node as a BACnet/SC hub in v1 | Makes the node network infrastructure, with failover, before the standby question is settled. Amended 2026-12-20: after the first release the node may host an integration hub for enrolled peers only; the site's SC hub waits for the standby pair ([sc-integration-hub.md](sc-integration-hub.md)) |
| A TUF repository with offline root keys held by the maintainers | The owner chose keyless signing (question 4): no keys to guard or lose. TUF metadata can be added later if mirrors are needed |
| Automatic return to the previous build at any time | After the window, real configuration and operating changes would be lost silently; a restore is a person’s act |
| Silent updates with no preflight | Contradicts the decided requalification stop |
| Tripping the agent stop switch for every update | It needs an administrator reset after each update, which makes routine updates a two-step chore |
| A passphrase at boot | A node must restart on its own after a power cut |
| Anonymous usage statistics, opt-out | No telemetry is simpler to state and to approve |
| The node installing, switching to and returning from its own builds | A build that crashed or hung cannot roll itself back; the unit's sandbox forbids the writes; a taken-over node could install code that outlives it (2026-12-20) |
| A host administration listener with its own accounts, beside the node | Two credential sets drift and get shared, and one more port needs approval. In the studied BMS (bms-coexistence.md), a chain published in 2025 (CVE-2025-3943 and CVE-2025-3944) went from the application's administrator, through a TLS private key the application and its host administration side shared, to that side and then to root. Host-level acts stay in the one API or at the console (owner, 2026-12-20) |
| The node changing IP addresses, time servers or SSH | Needs root in the node or a wider updater; the host already does it and IT expects to own it. The node shows them. Revisit for an appliance image with the reference hardware (AIO-21) (owner, 2026-12-20) |
| systemd's own versioned-directory updater (`systemd-sysupdate`) | Checks GPG-signed SHA256SUMS, not Sigstore, and has no health window or return. Its layout (versioned directories, a current link, a kept count) is reused |

## Follow-up work

Build issues AIO-263 to AIO-278 were cut on 2026-12-19, after acceptance. By release, as Linear holds them on 2026-12-22:

- **v0.2 Core:** clock trust from the operating system’s sync state (AIO-83, a comment there).
- **v0.3.1 Model:** node conditions (AIO-266 and AIO-1304) and health points (AIO-1303). Structured logs with redaction were built in v0.2 Core.
- **v0.4 Serve** (moved from v0.2 to v0.3 Watch when the milestones were first re-cut on 2026-12-20, and to v0.4 Serve when they were re-cut again that day; sign-in opens with the listener): interface roles and the HTTPS listener with the first-boot certificate and fingerprint (AIO-264), the egress guard and its client registry (AIO-868), beside first boot, local accounts, sessions and the last-administrator rule (AIO-112). The one-time code second factor (AIO-857) ships here too, because the owner’s default asks for one from the day the API opens, and so do the data key in a root-only key file and the secrets table (AIO-1027, split from AIO-265 on 2026-12-22), which its secrets and the listener’s private key need; controller backups at v0.7.1 (AIO-852) and the mail relay’s credential at v0.9 (AIO-98) use them later. OpenID Connect sign-in is at v0.17 (AIO-469).
- **v0.5.2 Install** (owner, 2026-12-24): what a node that only reads needs on a box in a building. The Debian package with its unit, directories and memory check (AIO-1157), a host firewall made from the interface roles until that of v0.12 is made from the exposure statement (AIO-1158, “The host firewall of v0.5.2”), a full bundle and its restore on a clean box, from the command line and without the updater ([configuration-identity.md](configuration-identity.md), “Restore”; AIO-1159), the security gate (AIO-1160) and the guide (AIO-1161). For the operator of that node: fault cases joined into the attention list (AIO-100, AIO-959) and a comfort call log (AIO-1251, AIO-1252; [occupant-services.md](occupant-services.md), “What comes when”). SQLite's triggers and views are off before a bundle can be restored (AIO-1054). The key file is read by the node itself, as before; the unit hands it over from v0.12. A patch, 0.5.3 and on, comes from a branch of its own with nothing in it but fixes ([release.md](../release.md), “A patch of v0.5.2”; AIO-1168) and is installed as a package over the one before; the updater with its return stays at v0.12. **Where a package comes from** is shown by a SHA-256 published beside it, and signing is v0.12's (AIO-273). Until then nothing but the person who installs it checks that sum, and nothing stops an older package from being installed over a newer one. Among v0.5.2 and its patches that loses nothing, because they have one layout; any other build refuses the store as soon as a table differs. The releases from v0.6 to v0.11.2 publish no package: from v0.5.2 the next step is v0.12, which takes the site over (AIO-1167). AIO-1162 closes it, and a run on a real box follows the tag (AIO-1163).
- **Until v0.11.2:** audit records are kept for the node's life: the signed export and pruning after it arrive at v0.11.2 with the node signing key (AIO-270, AIO-472), and the audit reader's export at v0.8.1 Operate (AIO-523) is unsigned and says so in the file and on screen (design lead, 2026-12-21, on the build lead's review).
- **v0.10 Sequences:** requalification on an update (AIO-223, with the AIO-64 build issue after the loose ends card on shadow periods).
- **v0.11 Agents:** the agent drain on update, AIO-272, with AIO-157.
- **v0.11.2 Harden** (split from v0.12, owner, 2026-12-22): sealing the data key to the TPM and rotating it (AIO-265); the node's own authority and signing key (AIO-471, AIO-472); site CA certificates, with the signing request, the upload and expiry alarms (AIO-267); audit retention and pruning (AIO-270); the exposure statement (AIO-268); the posture view's data and the Security page; a security review against IEC 62443-4-2 level 2 (AIO-278).
- **v0.12 First release** (the package, the firewall and the bundle build on their first parts of v0.5.2): the Debian package, archive, service unit and file layout, with the check that the memory limits are in force, the node's own comparison with `MemoryHigh` and the node condition of each (AIO-263); `kelva setup`, which shows that check and the clock chip's, and `kelva console`, the two terminal screens at the box (AIO-390, AIO-391); the node updater and its units (AIO-546), then the update path with preflight, start-up grace and health window (AIO-271), as Linear places both, in v0.12, not v0.10 (corrected 2026-12-20; the threat model's S11 row already puts the update path here); keyless release signing, the protected release workflow and environment, and the offline update file; the bill of materials (AIO-274); the support bundle (AIO-275); decommissioning (AIO-276), after the full bundle it takes (AIO-115); the listener security pass and the measured API limits (AIO-155); the last-administrator rule ships at v0.4 with the acts it limits; the install guide’s security chapter (a comment on AIO-219).
- **v0.17 Integrate** (after the first release, owner, 2026-12-22): the BACnet/SC node (AIO-277) and the offline authority command (AIO-579), with the node's signing batch; OpenID Connect sign-in (AIO-469) and the identity provider fallback (linked local credentials with the provider sign-in limit, AIO-269); roles from a provider group (AIO-953). Any of them can return to an earlier release if a first site needs it.

Feature map: FS-02’s BACnet/SC part, FS-24 and FS-28 can be marked designed once this note is accepted.

## Sources, and what was not checked

Read for this note:

- Linear AIO-177, AIO-64 and their comments; FS-02, FS-24 and FS-28 (AIO-24, AIO-46, AIO-50); the Node platform project’s issues.
- The gaps review and the loose ends doc, including its proposed AIO-64 answers.
- The accepted [configuration and identity note](configuration-identity.md) in full: sign-in, sessions, first boot, audit, versioning and handoffs. The other accepted notes (AIO-7, 8, 10, 15, 18, 19, 55, 56) through their decision records in project notes.
- rusty-bacnet at f7b6df9 (0.16.0): the README’s transport and cryptography sections, `bacnet-sc-codec`, and `ScNodeTlsConfig` in `bacnet-transport`.
- crates.io on 2026-12-19, versions only: tough 0.24.1, rcgen 0.14.12, instant-acme 0.8.6, cargo-cyclonedx 0.5.10, cargo-auditable 0.7.8, tss-esapi 7.7.0, sigstore 0.16.0, rustls 0.23.49.
- [Tridium BACnet/SC data sheet](https://www.tridium.com/content/dam/tridium/en/documents/document-lists/2022-0005-BACnetSC-Data-Sheet.pdf) (2022; may be out of date on licensing), a [Forest Rock knowledge base page](https://docs.forestrock.co.uk/bacnet-secure-connect-bacnet-sc) on hub certificates, and the European Commission’s [CRA implementation](https://digital-strategy.ec.europa.eu/en/factpages/cyber-resilience-act-implementation) and [open-source](https://digital-strategy.ec.europa.eu/en/policies/cra-open-source) pages.

Not checked:

- The TUF and ACME choices are candidates. On 2026-12-23 `tss-esapi` 7.7.0 was set aside (“Keys and the secrets table”). `instant-acme` 0.8.6 passed `cargo deny` and a type check for ARM64, but only with `default-features = false`, `aws-lc-rs` and a client that the node supplies. No other crate here was built or tried.
- The text of ASHRAE 135 Annex AB, IEC 62443-4-1 and 4-2, and Sigstore’s bundle format. What is said of them is from working knowledge.
- How many field devices support BACnet/SC today.
- Durations: the 15-minute health window, the 60-minute agent wait are proposals, not measurements. How long a preflight takes is for the board measurement (AIO-200).
- Anything about the edge reference box on a running board (AIO-200). From its maker's documents: it has no TPM, so there the data key is in the key file, and a carrier with a TPM 2.0 gets the seal.
- The Haystack client’s certificate handling.
