# Terminal screens in the kelva tool (AIO-388)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-388). This file is now the source: amend it by pull request.

Accepted by the owner on 2026-12-19, with the one owner question answered as recommended. Design only.

**Since acceptance.** The four changes listed under “Changes the accepted notes would need” are made: [node-lifecycle-security.md](node-lifecycle-security.md) holds the interface roles rule, and the configuration, toolbox and commissioning notes name `kelva setup` and `kelva console`. On 2026-12-20 the owner moved the screens to v0.12 First release (setup and console) and v0.7 Diagnose (`diag watch`), as the phasing below says. The release sweep of 2026-12-20 brought the node lifecycle, toolbox and commissioning notes in line with those milestones. Until v0.12, when the HTTPS listener itself is the fault, the box has only the service manager’s status and the system log.

**Amended 2026-12-20 by [certificate-tooling.md](certificate-tooling.md)** (AIO-785, owner; at v0.17 Integrate since 2026-12-22, with the sources it offers): `kelva setup` gains a certificates step after the Version step that records the listener's source and the crypto profile as pending for the first Administrator to confirm on the web page; `kelva console` gains a read-only Certificates pane; `kelva authority` gets its own laptop screens under the same rules. Rule 1 is unchanged by it.

## Verdict

Ratatui fits Kelva in a small, specific place: **full-screen terminal screens in the `kelva` tool for the moments when a person is at the box or on SSH and the web workspace is not reachable yet, or is the thing that is broken.** That is first setup on the box and a live node status screen, with a live diagnostics view later. It does not fit as a second operator or engineering interface: the web workspace stays the one place people operate and commission, and the plain `kelva` commands with JSON output stay the scripting and agent surface.

The case is stronger than usual because the owner’s own BACnet stack already ships a large Ratatui terminal UI (`bacnet tui` in rusty-bacnet), so the crate, the testing method and the house rules for showing field text on a terminal are already proven in this family of repositories.

It also closes a gap the design lead found in the accepted lifecycle note: on a box with two network interfaces, nothing says how first boot learns which one is management, and the HTTPS setup page only opens on management. A console setup screen is the natural answer.

## What Ratatui is today

Checked on crates.io and ratatui.rs on 2026-12-19.

| Fact | Value |
| --- | --- |
| Latest release | 0.30.2 (2026-06-19); 0.30.0 landed 2025-12-26. Still 0.x, so minor releases may break the API |
| Licence | MIT, for `ratatui`, `ratatui-core`, `ratatui-widgets` and `crossterm` 0.29. All pass Kelva’s `deny.toml` |
| Minimum Rust | 1.88 for the 0.30.2 crates (the 0.30.0 notes say 1.86); Kelva pins 1.99.1 |
| Shape since 0.30 | A workspace: `ratatui-core` (stable surface for widget authors), `ratatui-widgets`, and one crate per backend (crossterm, termion, termwiz, and termina added in 0.30.2). Apps keep depending on `ratatui` |
| Rendering model | Immediate mode: the app redraws the whole frame from its state each tick, and Ratatui writes only the cells that changed |
| Testing | `TestBackend` renders into an in-memory buffer, so screens are snapshot-tested with no terminal |
| Other | `no_std` support for embedded targets (not relevant here); an inline viewport that draws under the prompt without taking the screen |
| Adoption | About 33 million recent downloads; the common choice for Rust terminal UIs |

Useful companions, all MIT or MIT/Apache: `tui-qrcode` 0.2.7 (draws a QR code in the terminal), `ratatui-textarea` 0.9.5 and `tui-input` 0.15.6 (text entry), `tui-tree-widget` 0.24.1 (already used by rusty-bacnet), `insta` 1.49 (Apache-2.0, snapshots).

### What rusty-bacnet already does (dev at f7b6df9, 0.16.0)

- `bacnet-cli` builds its terminal UI on `ratatui` 0.30.2 with `default-features = false` and only `crossterm`, `layout-cache` and `unstable-rendered-line-info`. The manifest comment explains why: the default features would lock about 60 crates that are never built.
- The UI sits behind a `tui` cargo feature that is on by default; `--no-default-features` builds the one-shot commands without Ratatui or crossterm.
- Screens are tested with `TestBackend` and `insta` snapshots (`src/tui/tests/`), and the event loop has its own tests.
- `screen_text.rs` writes any control character, line or paragraph separator, or character a screen hides as `\u{..}` before it reaches the terminal, and cuts text that would flood it. Field devices and peers name things, so this is the house rule for hostile text on a terminal.

The troubleshooting toolbox note already decided that `bacnet tui` stays a laptop tool and is not shipped on the node. Nothing here changes that. Kelva would reuse the method, not the code.

## Where it fits

| Surface | Fit | Why |
| --- | --- | --- |
| **First setup on the box** (`kelva setup`, over the console socket) | Good | The box is often headless and reached by SSH or a serial console. Without it, the setup code is printed on the console and journal and everything else happens on the web page, which only opens on a management interface. A setup screen can pick interface roles on a two-interface box, then show the setup address, the code, the certificate authority’s fingerprint and a QR code a phone can scan. The QR code holds the setup address and the fingerprint only, never the setup code, so a photo of the screen does not give the code away. |
| **Node status at the box** (`kelva console`) | Good | The toolbox note now says `kelva console` replaces its “one small command over the console socket for when the HTTPS listener itself is the fault”. A live, read-only screen does that job better: listeners and their certificates, services and driver task states, network health, last health events, update and health-window state, clock trust. It is the node’s live process monitor. |
| **Live diagnostics** (`kelva diag watch`, later) | Reasonable | The point trace, exchange log and health counters change by the second. A live view helps an integrator on a laptop at the field side. The workspace device tab stays the main home; this is a convenience on the same catalog operations. |
| `kelva site plan` and `apply` | Poor | A plan is a diff that people read, paste into tickets and scripts check. Plain coloured text, plus a yes/no prompt for apply, is better. Ratatui’s inline viewport could draw progress, but it is not needed. |
| Checkout, functional tests, the sequence editor, operator views | No | Decided as web, phone-first or React Flow. A second interface would split the record and the rules. |
| Agents (MCP, scripts) | No | Agents and scripts use the JSON commands and the API. A terminal UI is only ever drawn when a person asks for it on a real terminal. |

## Rules for any Kelva terminal screen

Proposed as design-lead calls and accepted with the note.

1. **No writes to equipment from a terminal screen.** The console origin may use the Emergency level, so a screen that offers a write would be a new command surface with weaker review. Writes stay in the workspace and in deliberate `kelva` commands. The setup screen writes node settings only. *Amended by [`releases-and-channels.md`](releases-and-channels.md) (owner, 2026-12-20):* the setup screen's Version step may also start a switch to a newer release, and only while the store holds no published configuration, so no equipment is bound and no claim exists; no other screen starts an update act.
2. **Every screen has a plain twin.** Each screen is a view of catalog operations that also exist as plain commands with JSON output, so a screen reader user, a script or an agent gets the same facts. The screen opens only when stdout is a terminal and the person asked for it; `--plain` and a non-terminal stdout give the command’s usual output: its JSON document on stdout and its text on stderr. Terminal UIs read badly with screen readers (a grid, not a stream; redraws re-announce text), so the plain twin is the accessible path, not a fallback.
3. **Field text is hostile.** The node already cleans field text at intake (`FieldText` in `kelva-points`: capped at 256 bytes, control characters, separators, bidi marks, zero-width characters and tags replaced). The screen cleans every string again before it is drawn, because text from peers, the API and the socket reaches it too, and it uses the same rule set: the character classes move to `kelva-base`, which both `kelva-points` and `kelva-cli` already depend on, so there is one list. On a screen a cleaned string is capped at 256 bytes and cut with a marker to fit its cell. Untrusted text is shown as data, in its own field or after a label, never inside a sentence the node writes.
4. **It works on a serial console.** 80 by 24, no mouse, ASCII borders available, colour off under `NO_COLOR` or a dumb terminal, and the terminal restored on any exit, panic included.
5. **Quiet redraws.** Redraw on change and on a slow tick, never a spinner loop, so SSH over a weak link and screen readers are not flooded.
6. **Secrets.** The setup screen may show the setup code and the fingerprint, which exist to be read at the box. It never shows the recovery key (see the owner question) or any stored secret.

## Where it lives

- In **`kelva-cli`** behind a `tui` cargo feature, on by default, built the way rusty-bacnet builds it (`default-features = false`, crossterm only). The `kelva` tool is installed on the box with the node and talks to it over `/run/kelva/console.sock` with origin “console”. In v0.1 `kelva` has only `id new`; the socket client and the site commands come with AIO-262.
- **`kelva-node` gains no terminal crates.** The daemon stays free of Ratatui and crossterm; its own commands (`--check`, `recover`, `restore`, `decommission`) stay plain.
- The screens call the same API operations as everything else. `kelva-cli` depends on `kelva-base` only today; the screens arrive with the generated API client of AIO-262 and add no new dependency rule.
- **The client is bounded.** Every call from a screen or a plain command has a time limit and a size limit on the answer, and a call past either is refused with a typed error and shown as such; a screen never waits forever or reads without end.
- Cost: a release build of `kelva` grows by the Ratatui and crossterm crates. rusty-bacnet’s trim keeps that small; measure it when the first screen lands.

## Testing

- Each screen is rendered with `TestBackend` at 80 by 24 and at a wide size, and compared as an `insta` snapshot, as rusty-bacnet does.
- The event loop is driven by scripted key events against a fake node on the console socket: stale or missing values, the node going away mid-screen, a socket that refuses, a fake node that floods and one that stalls (both end in the typed refusal), a terminal resized to too small.
- The sanitiser gets property tests over arbitrary strings, and a test that the screen and `FieldText` use the same character classes.
- The plain twin and the screen read the same operation; a test holds that they show the same facts.

## Changes the accepted notes would need

- **Node lifecycle and security (AIO-177), interface roles:** on a box with more than one interface, first boot opens the HTTPS listener on none of them until roles are set at the console with `kelva setup` (or in `node.json`). A one-interface box keeps today’s rule (both roles).
- **Configuration and identity (AIO-17), first boot:** the setup code is also shown by `kelva setup` on the console socket. A caller there already proved presence by holding operating-system rights to the socket, which is the same proof as reading the journal.
- **Troubleshooting toolbox:** the “one small command over the console socket” becomes `kelva console`, with `kelva console --plain` as its text form.
- **Engineering and commissioning (AIO-176), the kelva tool table:** add `kelva setup`, `kelva console` and later `kelva diag watch`, with the rules above.

## Version step and Updates pane

Added by [`releases-and-channels.md`](releases-and-channels.md) (owner, 2026-12-20). The certificates step and pane
are in [`certificate-tooling.md`](certificate-tooling.md); this section holds only the release parts.

- **`kelva setup` steps:** a check of the box first (the memory limits are in force, the clock chip keeps UTC; each
  says what to change and none stops the setup), then interface roles, then **Version**, then certificates, then the address, setup code,
  fingerprint and QR code. The Version step first asks "check for a newer release now?" and contacts nothing before
  the answer (lifecycle note, question 8); on no or an unreachable index it shows the installed version and moves on.
  It is the one terminal screen that may start a switch (rule 1 as amended), and only while the store holds no
  published configuration, so no equipment is bound and no claim exists.
- **`kelva console` Updates pane**, beside the Certificates pane: the running build and channel, the waiting
  release, the six update stages (Find, Get, Verify, Preflight, Apply, Watch), the health window checklist and the
  updater's last result. Read only: update acts stay plain commands (`kelva update …`), which are its plain twin.
- **`kelva release` on a laptop:** a picker screen over the signed index; `kelva release list --json` is its twin.

## Phasing

| Milestone | What |
| --- | --- |
| v0.4 Serve | Interface roles (AIO-264): until `kelva setup` exists, a two-interface box takes its roles from `node.json` |
| v0.7 Diagnose | The sanitiser and the screen test harness (AIO-389), after the generated client (AIO-262); `kelva diag watch` over the diagnostics operations (AIO-392) |
| v0.12 First release | `kelva setup` beside first boot (AIO-112, AIO-390) and `kelva console` beside health points (AIO-1303, AIO-391), moved there by the owner on 2026-12-20; the Version step, the Updates pane and the `kelva release` picker ([releases-and-channels.md](releases-and-channels.md)) |
| Later | Nothing else unless a need shows up in the field |

## Open for AIO-264 and AIO-390: how `kelva setup` writes node settings

`/etc/kelva/node.json` is edited by the administrator and takes effect at restart ([configuration-identity.md](configuration-identity.md)). The service runs as `kelva`, sandboxed with read-only system directories ([node-lifecycle-security.md](node-lifecycle-security.md)), and the tool runs as a `kelva-admin` user. The node never writes the file: the host firewall is made from it, so it belongs to root, and the node can only read it (design lead, 2026-12-24, AIO-1158). Still to settle before either is built: how the tool writes it with the administrator's own rights, and how chosen roles take effect before the HTTPS listener opens without a restart. The file is JSON and its comments are `note` fields, so a tool can write one role and lose no `note` ([data-and-service-patterns.md](data-and-service-patterns.md), “File formats”).

## Owner question

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | How much of first setup should the terminal do? | Console setup and status screen: interface roles, then the address, setup code, fingerprint and QR code; accounts and the recovery sheet stay on the web page, where the sheet can be printed and confirmed | Decided 2026-12-19, as recommended |

## Sources

- [Ratatui 0.30 highlights](https://ratatui.rs/highlights/v030/), [0.30.2 highlights](https://ratatui.rs/highlights/v0302/), crates.io API for versions and licences (2026-12-19)
- [The text mode lie: why modern TUIs are a nightmare for accessibility](https://xogium.me/the-text-mode-lie-why-modern-tuis-are-a-nightmare-for-accessibility)
- rusty-bacnet dev at f7b6df9: `crates/bacnet-cli/Cargo.toml`, `src/screen_text.rs`, `src/tui/tests/`
- kelva `development` at 1bd7635: `docs/design/node-lifecycle-security.md`, `configuration-identity.md`, `troubleshooting-toolbox.md`, `engineering-commissioning.md`; `crates/kelva-cli`
