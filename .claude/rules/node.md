---
paths:
  - "crates/kelva-base/**"
  - "crates/kelva-node/**"
  - "crates/kelva-cli/**"
  - ".github/**"
  - ".agents/**"
  - "scripts/**"
  - "Cargo.toml"
  - "deny.toml"
  - "rust-toolchain.toml"
  - ".config/**"
---

# kelva-base, kelva-node, kelva-cli and the repository tooling

Source: [`docs/design/configuration-identity.md`](../../docs/design/configuration-identity.md)
(AIO-17), [`settings-and-rights.md`](../../docs/design/settings-and-rights.md) (AIO-548),
[`node-lifecycle-security.md`](../../docs/design/node-lifecycle-security.md) (AIO-177),
[`certificates-and-keys.md`](../../docs/design/certificates-and-keys.md) (AIO-576),
[`terminal-screens.md`](../../docs/design/terminal-screens.md) (AIO-388),
[`agent-experience.md`](../../docs/design/agent-experience.md) (AIO-569),
[`assistant-process.md`](../../docs/design/assistant-process.md) (AIO-779),
[`logging.md`](../../docs/design/logging.md) (AIO-796),
[`certificate-tooling.md`](../../docs/design/certificate-tooling.md) (AIO-785),
[`site-link.md`](../../docs/design/site-link.md) (AIO-51),
[`remote-administration.md`](../../docs/design/remote-administration.md) (AIO-560),
[`sc-integration-hub.md`](../../docs/design/sc-integration-hub.md) (AIO-786),
[`node-updater.md`](../../docs/design/node-updater.md) (AIO-546),
[`releases-and-channels.md`](../../docs/design/releases-and-channels.md) (AIO-273), the budgets per
hardware class in [`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393),
`AGENTS.md` and the owner decisions recorded on them. If a rule here disagrees with a
note or a later decision, the note wins: tell the lead so this file is corrected.

## The bottom crate

- `kelva-base` sits below every other node crate and depends on none of them. It holds the entity id
  type with the one prefix register (AIO-109), and is the home of the clock port (AIO-244), the
  node journal (AIO-79), the field-text character classes that `FieldText` and the screens share,
  how a crate opens the node store (feature `store`), and the log record, the log event register
  and the log segment reader, so `kelva logs` reads the store offline (`logging.md`). The port will also report lost time: wall time that went forward without the
  boot clock (AIO-405).
- An id is a type prefix and a ULID in lower-case base 32, never derived and never reused. A new
  entity kind adds a row to the register.
- `kelva-base` also has the node store. Whoever starts the node opens it once; a crate changes its own
  tables only through `Writer::change`, and a change of which it says "not known" sends nothing.

## The command line tool

- `kelva-cli` builds `kelva`, the tool for people and scripts. It depends on `kelva-base` only and
  sits beside `kelva-node`: neither depends on the other, and it never opens the node store.
- It prints one JSON document on stdout and text for a person on stderr, and exits 0 (yes), 1 (no) or
  2 (error), as [`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md) says.
  The JSON carries the problem document's `code` and an `outcome` of refused, failed or unknown, so an
  agent driving the terminal branches on the same codes as `/mcp`. Run with an agent credential, the
  agent is the principal.
- `kelva mcp connect` bridges a stdio agent host to the node's `/mcp`: it holds the agent's renewal
  secret (from an environment variable or a file, never an argument), renews the access token, and
  holds no tools, caches nothing and answers nothing itself.
- `kelva login` signs a person in through the browser with a device code, so the session is theirs and
  carries their origin and, on a remote road, a fresh second factor (v0.4, AIO-814). `kelva settings list`,
  `explain` and `change` (same issue) call the three settings operations and nothing else; bounds, direction and rights are the node's, and a refusal prints the node's reason code.
- Terminal screens (`kelva setup`, `kelva console`, `kelva diag watch`) sit behind the `tui` feature,
  on by default. They never write to equipment, have a plain or JSON twin, clean all device text, work
  at 80 by 24, obey `NO_COLOR` and give the terminal back after a panic. `kelva-node` gains no
  terminal crates. Ratatui comes in with `default-features = false` and crossterm only; each screen
  has `TestBackend` snapshot tests at 80 by 24 and a wide size, and a test that it and its plain
  twin show the same facts. The plain twin is the usual output: JSON on stdout, text on stderr.
  Screen text is cleaned again with the same character classes as `FieldText`, kept in `kelva-base`,
  capped at 256 bytes and shown as data, never inside the node's own sentences. Every client call has
  a time and size limit with a typed refusal. Tests drive the event loop with scripted keys against a
  fake node (stale, gone, refusing, flooding, stalling) and property-test the sanitiser.

## The node

- `kelva-node` is the only crate that wires the others together.
- Four kinds of data: node settings (a small TOML file per box, only what the node needs before
  its store opens; console only), site configuration (revisioned,
  one stream with section digests), secrets (encrypted, referenced by id) and operating state. The
  store is the authority; the site directory of JSON files is a two-way view.
- A restored node starts with automation stopped and writes off until an administrator resets them.
- Sign-in: local accounts plus an optional identity provider (OIDC). The fixed roles are Viewer,
  Analyst, Owner, Operator, Technician, Engineer, Administrator, Auditor and Security administrator;
  site-defined roles from the rights register join them in the first release. End access only cuts
  access and never enables or grants. Before the site is owner-held, no act or `access` publish may
  leave it without a local Administrator who can sign in with no provider link; check and act are one
  store transaction. Nobody changes their own outside-party mark. An "owner administrator" is an Administrator marked as the site's own, not
  the Owner role. A site is owner-held from the first sign-in of one, for good: a lockout, a disable or
  a restore never undoes it. From then only an owner administrator changes a mark, makes an account
  marked as the site's own, gives such a person Administer access, End access, End outside access or
  Accept handover, resets the sign-in of one who holds them, adds, changes or removes an identity
  provider marked as the site's own, or gives an outside party back what the owner's side ended (a new
  or renewed grant, token or window included; a restore on the same box keeps it ended); anyone else is
  refused with `access.needs_owner_administrator`. On an owner-held site no act by an
  outside party leaves it without an owner administrator who can sign in by any road, a provider
  included, and no act by anyone takes the last one who can sign in with a password and no provider
  link (`access.last_owner_administrator`). An outside party's account counts in neither test.
- Provider groups (v0.12): a row gives a role only if that role holds none of the rights the register
  gives to the Administrator alone, site-defined roles included, checked over the whole `access`
  section at every publish (`access.not_by_group`). Claims are bounded before they are read, and a list
  over a bound gives no role. A row carries no remote flag, mark or company, and never gives back what
  was ended, a copied role included. On an owner-held site, rows of the owner's provider are an owner administrator's.
- A linked local password and a group role stop at the provider sign-in limit (a setting, 30 days,
  1 to 90). Only the person links their own account, and nobody unlinks their own. An account of
  the site's own never links to an outside party's provider; an owner administrator may mark a person
  from the owner's provider as an outside party.
- An owner administrator is "vouched for" by a `kelva-node recover` code at the box, or through another
  who is; never by first setup, an outside party or themself, and a restore never gives it.
  Remove signed evidence is the one right that needs it (`configuration-identity.md`).
- Settings: every tunable is declared once in the settings register in `kelva-base` (default,
  bounds, safer direction, scopes, group, owning note). No duration, rate, count or size a site
  might tune is a literal in code; a protocol limit or hostile-input bound may stay a constant and
  is listed as a fixed floor. A value outside bounds, a site range or a lock is refused with a
  reason code, never clamped. A looser change, and every change in a safety group, needs the
  group's right and Administer access, a fresh sign-in and a reason; agents never change a
  setting. Box settings live in the store under Administer node; units are typed as base kinds
  in `kelva-base` and physical units named by unit-register key.
- Rights: every right is declared once in the rights register, with whether an agent may ever
  hold it; roles, Cedar action groups and the authorization matrix are generated from it. A
  role never holds a by-name right, and editing a role you hold is refused.
- Every act passes one decision function with Cedar behind it (AIO-113). Roles are action groups;
  the shipped refusals are forbid policies with reason codes; each grant row becomes one permit
  built as JSON, never pasted text; the policy set is validated strictly at publish and at every
  start. Any error in the engine's answer refuses, with its own reason code, and is journaled.
  Stop switches, session, sign-in freshness and time are request context, and the principal and
  sponsor are read fresh per request, never from the copy rebuilt at publish. The sponsor ceiling
  and the explain step stay in Rust around the engine.
- Packaged for x86_64 and arm64 Linux, systemd with a watchdog. HTTPS on the management interface
  only, BACnet/IP on the field interface; no plain HTTP, no metrics port, nothing outbound required,
  no telemetry ever. The update check is off by default.
- Releases are signed keylessly in CI (no TUF repository of our own; the updater walks Sigstore's TUF root).
- Certificates and keys ([`certificates-and-keys.md`](../../docs/design/certificates-and-keys.md)):
  every TLS surface takes its groups and suites from the one crypto policy, spelled out, never a
  library default; the listener is TLS 1.3 only unless the TLS 1.2 setting (off) is on, and then
  AEAD suites only; hybrid key exchange first; never a downgrade retry. Bundles go only to age's
  hybrid recipient, with the `age` crate's default features off. The node signing key is a pair,
  Ed25519 and ML-DSA-65, and a document passes only when both signatures verify. Every key and
  certificate is a row in the key register (`ky_`, `ce_`; enrolled peers `pe_`, trusted key digests `kd_`); no API answer, log or export carries
  private key bytes. Certificates, chains, batches, revocation lists and CA interchange archives
  are hostile input with the note's size, count and depth bounds. The node authority signs only the
  listener certificate; the node never signs for another device. `kelva authority` refuses to run
  where a node store exists.
- Only the node updater (`kelva-updater`, package-owned, its own oneshot unit, root with no capabilities, no
  listener, no keys; [`node-updater.md`](../../docs/design/node-updater.md)) writes installed builds under
  `/var/lib/kelva/builds/`, moves the build links and writes the node unit's settings drop-in. Every step on node
  data runs as `kelva`. The node asks through `/var/lib/kelva/updates/request`, whose grammar names no path, and
  reads the result as untrusted text. Which stop keeps claims, one row per reason, is under "Supervising the parts" below.
  `/var/lib/kelva` is root-owned; the updater's limits act
  (v0.4) writes the node unit's settings drop-in. No host administration listener or second set of accounts; IP
  addresses, time servers and SSH stay with the host.
- Releases ([`releases-and-channels.md`](../../docs/design/releases-and-channels.md)): one verifier, `kelva-base`
  feature `release-verify`, used by the updater, the node and the `kelva` tool; it requires the identity
  `release.yml@refs/tags/v<manifest version>` (source ref checked too), the source digest equal to the manifest's
  commit, the numeric repository and owner identifiers, a GitHub-hosted runner and a timestamp authority's
  timestamp, and has no network client. A release file is read by fixed members in a fixed order within bounds
  before anything is parsed; the TUF snapshot is walked before the manifest is verified; every `build` entry for the
  box's architecture must be present exactly once in `build.tar`, and nothing else, and every `advisory` entry
  exactly once under `advisories/`, and nothing else. The updater hashes an advisory and never parses it; the node
  does, in the child process, and one it cannot read never blocks an update. One manifest per product and
  version covers every architecture. Each manifest names its `product`,
  checked against the inbox name. The index is signed with `issued` tied to its timestamp and an expiry of at most
  14 days, and only says what exists: channel and automatic apply read the verified manifest, never the index. The
  Sigstore TUF snapshot is walked by the TUF client rules (root N+1, threshold of old and new keys; targets version
  floor; trusted root replaced only from a higher targets version); expiry is ignored, the floors are not. Until 1.0
  every build carries every conversion since the first layout at a site (the layout number's set:
  node store, history SQLite file, bundle and audit export envelopes, site directory, canonical
  documents and device profiles); a layout changes only at a
  minor version, and sealed history files are never converted.
  Automatic apply goes no further than security patch releases of the running minor version on the node's channel,
  in the update window. Terminal screens never start a switch, except the setup Version step, which asks before it
  contacts anything, while no configuration is published.

## Supervising the parts

Source: [`supervision-recovery.md`](../../docs/design/supervision-recovery.md) (AIO-537).

- The log writer is never parked or stopped by a person (`part.not_stoppable`); after three abandoned
  threads it is wedged, journal only, with a High alarm, until `parts.restart` or a node restart.
- Every running part is a child of the one supervisor in `kelva-node`, declared with its class
  (core, service or job), restart rule, restart limit, back-off, stall limit, stop limit and group.
  The figures (3 restarts in 10 minutes, 1 s to 60 s, and the rest) are defaults: every one is a box
  setting with bounds, listed in the note's "Settings" table, read at each decision. A child marks progress on its heartbeat; a silent child is
  stalled.
- A core fault ends the process with a crash record and keeps every claim; the next start checks
  them. A service fault restarts the service in place; past its limit it is parked and the core
  runs on. A job is cancelled at its deadline. Never release claims on a self-restart.
- Claims are kept only when the node ends the process itself after an in-band request:
  `node.restart` (its own exit code; the unit restarts it) or the updater's console stop for an
  update. A return stop releases this start's claims; a restore or rollback stop releases all. A stop signal is always a
  planned shutdown: release automation claims, list operator overrides. Never read intent from
  the signal. One `end` line per start: the node writes it when it exits itself, else
  `ExecStopPost=`.
- A lease renewal never writes the store.
- Three unclean ends in 30 minutes start the node restricted, with Stop all automation tripped by
  the node. In a restricted start, record the stop and run the release sweep with only the driver
  write half running, before collection, the scan threads and the services; no start-up grace. The
  unit never gives up restarting. The start log is hostile input to its root reader.
- Core and services run on two Tokio runtimes; the console socket and the watchdog ping are on the
  core one. The ping goes out only while every core child shows progress.
- Release builds unwind: never set `panic = "abort"`. Change shared state only in steps that cannot
  panic halfway; never hold a lock across an await.
- A service never runs its own code inside a store transaction: it hands the writer a prepared
  change, and its writer thread runs only SQL. A service transaction past 2 s is interrupted.
  Every change checks its writer's generation, so an abandoned writer cannot commit.
- A core write that would raise authority fails with a typed busy error when the lock is taken;
  a release goes ahead from memory.
- The node heartbeat object advances only when the watchdog ping goes out.

## Repository tooling

- `.agents/gate.sh` is the single source of the build, lint and test commands. CI calls it; the
  workflow only chooses the part. Do not restate its commands elsewhere.
- One required status, `CI OK`. Actions pinned by full commit SHA with the tag in a trailing
  comment.
- The toolchain is the highest channel among the pinned dependencies.
- `deny.toml` is widened only under an issue. A failing gate is fixed at its cause.
- The node package ships the `kelva-agent` group, the `tmpfiles.d` entry for `/run/kelva-agent/`
  (`kelva:kelva-agent 0750`) and the socket unit `kelva-node-agent.socket` (`Service=kelva-node.service`,
  `PartOf=kelva-node.service`, `RemoveOnStop=yes`, `FileDescriptorName=agent`; the node unit names it
  in `Sockets=`), made by systemd, never by the node; a connection
  never starts a stopped node, and a node with no `agent` descriptor runs normally. No node unit names
  `kelva-assistant.service`; the node cannot start, stop or reach the assistant, and nothing in a node
  crate depends on the assistant package. A missing or failed assistant build never blocks an update.

## Logs

- The node log goes to the node's own log store under `/var/lib/kelva/logs/`; warn and worse, and
  everything before the store opens, also go to the system journal. A fact that must last is a
  journal entry, never only a log line.
- Every log event is declared once in the log event register with its category, default severity
  and a class for each field (plain, personal, site detail, field text, secret). No undeclared
  event, no unclassed field, and a secret field is never written.
- Nothing waits on the log: the queue is bounded and lossy and counts drops; over the daily write
  share the store drops debug, then info; warn and worse have a reserved lane and drop only past a
  hard ceiling, counted, with an alarm. Anything the store refused goes to the system journal.
- Field text never goes into a message: templates plus classed fields. Values that may carry a
  secret (URLs, request lines, error chains, exchange records) use self-redacting types.
- Segment files are hostile input to every reader, `kelva logs` offline included.
- Destinations (OpenTelemetry over HTTPS, syslog) push, as one of the two scoped exceptions to pulling (the other is the copy of sealed
  history files and scheduled bundles to the site's archive target, `histories.md`),
  reading the store by a cursor kept in the log store directory; they are bounded in time and
  response size, and go through the egress guard; the node uses its own HTTP client, not an SDK
  exporter. Redaction works on field classes, never on matching text.
- Logs are deleted by age only with a trusted clock; a clock step can shorten a timed raise, never
  extend it. `auth` records and personal fields need Read audit as well as Read logs.

## What leaves the node

- Deliveries of one event, act or report (webhooks, alarm email and web push, and OpenADR reports,
  as `driver-model.md` groups them; the heartbeat travels as email or a signed webhook, the morning brief as email) go through
  the one outbox to a registered receiver: an Administrator registers webhooks, the OpenADR server
  and shared addresses, and each person registers their own address and browser subscriptions.
  A delivery is not a copy of node data; a receiver that wants a complete copy reads by cursor
  (site-link.md).
