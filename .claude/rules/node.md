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
[`terminal-screens.md`](../../docs/design/terminal-screens.md) (AIO-388), the budgets per
hardware class in [`performance-budget.md`](../../docs/design/performance-budget.md) (AIO-393),
`AGENTS.md` and the owner decisions recorded on them. If a rule here disagrees with a
note or a later decision, the note wins: tell the lead so this file is corrected.

## The bottom crate

- `kelva-base` sits below every other node crate and depends on none of them. It holds the entity id
  type with the one prefix register (AIO-109), and is the home of the clock port (AIO-244), the
  node journal (AIO-79) and the field-text character classes that `FieldText` and the screens share. The port will also report lost time: wall time that went forward without the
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
- Sign-in: local accounts plus an optional identity provider (OIDC). Six fixed roles; site-defined
  roles from the rights register join them in the first release.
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
- Releases are signed keylessly in CI (no TUF in v1).
- Only the node updater (`kelva-updater`, package-owned, its own oneshot unit, root with no capabilities, no
  listener, no keys; [`node-updater.md`](../../docs/design/node-updater.md)) writes installed builds under
  `/var/lib/kelva/builds/`, moves the build links and writes the node unit's settings drop-in. Every step on node
  data runs as `kelva`. The node asks through `/var/lib/kelva/updates/request`, whose grammar names no path, and
  reads the result as untrusted text. Stops, one row per reason: `node.restart` and a console stop for an update keep claims;
  a console stop for a return releases those placed since that start; one for a restore or a rollback releases all;
  a stop signal is always a planned shutdown that releases. `/var/lib/kelva` is root-owned; the updater's limits act
  (v0.3) writes the node unit's settings drop-in. No host administration listener or second set of accounts; IP
  addresses, time servers and SSH stay with the host.

## Repository tooling

- `.agents/gate.sh` is the single source of the build, lint and test commands. CI calls it; the
  workflow only chooses the part. Do not restate its commands elsewhere.
- One required status, `CI OK`. Actions pinned by full commit SHA with the tag in a trailing
  comment.
- The toolchain is the highest channel among the pinned dependencies.
- `deny.toml` is widened only under an issue. A failing gate is fixed at its cause.
