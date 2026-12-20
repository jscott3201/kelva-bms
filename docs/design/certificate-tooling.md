# Design note: certificate setup and renewal tooling (AIO-785)

Status: proposed on 2026-12-20; all five owner questions were answered that day, each as recommended (see Owner decisions); awaiting the owner's acceptance of the note. Design only: nothing here is built or measured, and every figure is a starting value. Tracked on AIO-785. It builds on [certificates-and-keys.md](certificates-and-keys.md) (AIO-576) and changes none of its decisions: the offline site authority, the separate BACnet/SC issuing CA, 90-day lives, revocation lists, the key register and the origin rules stand. It adds the tooling that carries them, and it shares one `kelva` binary and one terminal shell with the release tooling of `releases-and-channels.md`, designed beside it.

## Summary

Certificates get easy when a person makes three choices once and the tools carry them from then on: where each certificate comes from, which crypto profile the site follows, and who renews.

1. **The node is an ACME client for its listener** (RFC 8555, with renewal information from RFC 9773), against any ACME server, on the site or hosted, from v0.12. It answers `tls-alpn-01` on its own HTTPS port, so it needs no port 80 and no DNS credential (owner question 1, decided 2026-12-20). Public names by DNS challenge stay after the first release, as decided.
2. **Named crypto profiles align post-quantum settings across a deployment:** `Standard` and `Post-quantum strict`. The authority signs the profile into each enrolment, setup applies it as a settings draft, and the posture view shows every value that differs and what still stops strict (owner question 2, decided 2026-12-20).
3. **A hand-renewed choice** for sites with no network path to any issuer: one-year authority-issued lives, kept visible on the posture view. The default stays 90 days (owner question 3, decided 2026-12-20).
4. **`kelva authority` gets a terminal console on the laptop** that holds many sites, each with its own root, and runs a renewal round across the nodes an integrator looks after (owner question 4, decided 2026-12-20).
5. **The node's screens gain certificates:** a step in `kelva setup`, a pane in `kelva console`, a `kelva certs doctor` command and a trust kit download. Every screen has its plain twin.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| The site authority runs offline on a laptop; the node never signs for other devices ([certificates-and-keys.md](certificates-and-keys.md), question 3) | Kept. An ACME or BACME server is another party; the node is only ever its client. Kelva ships no online CA server before BACnet's enrolment annex is published |
| Every chain a node installs must reach an anchor already trusted for its purpose; adding trust is local only (same note; [remote-administration.md](remote-administration.md)) | Applied to every source below, and adding an ACME server counts as adding trust |
| 90-day lives plus revocation lists (question 6) | The default for every source. The hand-renewed choice is a value of the existing life setting, under its 398-day ceiling |
| Batch and CA interchange archive enrolment at v0.12; network enrolment after the first release (question 7) | Unchanged. The renewal round makes the batch path quicker; it does not replace it |
| Certificates and cryptography is a safety group with fixed floors ([settings-and-rights.md](settings-and-rights.md)) | A crypto profile is only a set of values for that group, so every existing rule applies to it |
| Terminal screens: plain twin, no equipment writes, 80 by 24, field text cleaned again ([terminal-screens.md](terminal-screens.md)) | Every screen here follows them. The setup screen's rule widens to Manage certificates acts at the console |
| Releases signed with Sigstore and checked by `kelva-updater`, which holds no TLS key ([node-updater.md](node-updater.md)) | Certificates never touch the updater |
| No plain HTTP (fixed floor) | Rules out the `http-01` challenge |

## Certificate sources

Each purpose in the key register names one **certificate source**, and one renewal loop in the node serves every source. The register gains a `source` field.

| Source | Purposes | Renews | Person needed |
| --- | --- | --- | --- |
| Node authority (default, decided) | Listener | At half its life, automatically | Never after the first trust |
| ACME server (owner question 1) | Listener | At the server's renewal window; with a third of the life left where the server gives none | Once, to add the server locally |
| Site authority by signing batch (decided) | Listener, each BACnet/SC network, field SC devices | Batch ready 45 days before the end (60 when hand-renewed) | Every renewal; remote allowed with a fresh second factor |
| Outside authority by hand (decided) | Listener, BACnet/SC | Request ready 45 days before the end | Every renewal |
| BACME server (after the first release) | BACnet/SC | As the server answers | Once, to add the server and its API key locally |

A failed renewal never falls back to another source by itself. The existing alarms at 30 and 7 days carry it.

## ACME for the listener

**Adding a server.** An Administrator gives the server's directory URL, the anchor its certificates chain to (already trusted for the listener, or added in the same local act), an optional external account binding key, held as a secret under Manage secrets, and an optional ACME profile name. Adding a server adds a trust source: it is marked as widening remote reach, so a remote add is refused with `setting.remote_cannot_widen`, as a trust anchor add is. Removing the server and asking for a renewal now are allowed remotely with a fresh second factor.

**The account key.** A new key register purpose, `acme account`: ECDSA P-256, because ACME's request signatures have no post-quantum algorithm yet. It signs ACME requests only, never a certificate, and is replaced when the server is removed.

**Orders.** An order names only the names and addresses the node owns, the same set the node authority is constrained to. The listener answers `tls-alpn-01` (RFC 8737) from a separate certificate resolver that serves only the `acme-tls/1` protocol and only while an order is open; every other handshake gets the listener certificate. The issued chain is checked like a signing batch reply (key, names, purpose, anchor, life no longer than the 398-day ceiling), recorded in the key register, and swapped in under the reachability confirm window.

**Timing.** The node asks the server's renewal information endpoint for its window and renews at a random moment inside it; where the server has none, it renews with a third of the life left. A failure retries with backoff from 1 minute to 6 hours, with jitter.

**Hostile input.** Every answer from the server is refused with a typed error past 64 KiB for one JSON answer or one chain, or 30 seconds for one call. The client is `instant-acme` (0.8.6, Apache-2.0, on rustls and aws-lc-rs), which has `tls-alpn-01`, external account binding, renewal information and profiles; its HTTP client is a trait, so the node supplies one that enforces these bounds.

**Which servers.** Any server that speaks ACME: an online CA the site already runs, one an integrator sets up on a small box at the site with its issuing CA signed by `kelva authority`'s root (the guide shows how), or a hosted one. The guide names no product as required.

## Crypto profiles

A profile is a named set of values for the Certificates and cryptography settings group, nothing more (owner question 2).

| Setting | `Standard` | `Post-quantum strict` |
| --- | --- | --- |
| Listener key exchange | `prefer-hybrid` | `hybrid-required` |
| TLS 1.2 on the listener | Off | Off |
| Each BACnet/SC network's key exchange | `prefer-hybrid` | `hybrid-required` once the hub's session report shows a hybrid group (the existing precondition); until then `prefer-hybrid`, with a posture row naming the hub |
| BACnet/SC authentication | `any-supported` | `ml-dsa-required` on networks whose devices all qualify for the opt-in ML-DSA hierarchy; others unchanged and listed |
| Outbound clients | `prefer-hybrid` | `prefer-hybrid`; every server that negotiated a classical group is listed on the posture view |
| Hierarchy for a new SC network in `kelva authority` | ECDSA | The all-ML-DSA hierarchy where the network qualifies |

- `kelva authority init` asks for the site's profile and writes it, signed, into every enrolment. `kelva setup` shows it in its certificates step and applies it as a settings draft that an Administrator publishes. Any value can still be changed later, within the floors.
- The posture view (AIO-278) shows the profile name, every value that differs from it, and a **what stops strict** list built from session reports: each hub, device and outbound server still on a classical group or certificate. `kelva crypto report --profile` gives the same list as JSON.
- A profile is not a floor the node enforces: integrators keep the settings. It records what the site meant, and the posture view shows where the site falls short of it.

## The `kelva authority` console

The authority is the same `kelva` binary that ships in the laptop archive beside the node packages (`releases-and-channels.md`). It holds one directory per site, each with its own root, passphrase and recovery copy (owner question 4); roots are never shared between sites, so one leak cannot pose as every site. The site keys are unlocked only inside `sign`, `revoke` and `rollover`.

| Screen | Shows and does |
| --- | --- |
| Sites | Every site directory: profile, nodes enrolled, next certificate due, the oldest revocation list's next update, and a badge when a batch waits |
| Init | Profile choice, passphrase twice, the recovery copy, then the root and issuing CA fingerprints, large enough to read aloud |
| Enrol | The node's two signing key fingerprints beside an empty field. The person types the last two groups of each from the node's console or recovery sheet; a mismatch refuses the enrolment |
| Sign | One row per request: purpose, subject, names, algorithm, and whether it keeps the names of the certificate it replaces. Renewals with unchanged names can be approved together with one key; anything new is approved row by row |
| Round | The renewal round: fetches each enrolled node's due batch over the API, signs them all in one unlock, and returns each reply; per node it shows fetched, signed, installed, or held for a local trust add |
| Rollover | The two-slot BACnet/SC rollover as a checklist: every device that holds the old CA, ticked as session reports show the new one |

In a round the person signs in to each node, which is remote with a fresh second factor under the existing origin rules. Fetching and returning use that sign-in, and the site keys are unlocked between the two, for the signing step only. A reply that brings a new issuer is still held on the node until it is added locally. Every screen has a plain twin with JSON output (`kelva authority sites --json`, `kelva authority round --plain`).

## Hand-renewed sites

The default stays 90 days. When `kelva authority init` or `kelva setup` is told that a site has no network path to any issuer and is renewed on visits, it offers **hand-renewed** (owner question 3): authority-issued listener and SC leaves live one year, and the batch is ready 60 days before the end. The posture view keeps a row, "hand-renewed: certificates live a year", so the choice stays visible. These are existing setting values under the 398-day ceiling.

## On the node

- **`kelva setup`, certificates step.** After interface roles and the Version step (`releases-and-channels.md`): choose the listener's source (node authority, an ACME server, or a site authority signing request to carry out), see the crypto profile and the hand-renewed choice, then go on to the address, code, fingerprint and QR code, as decided. At the console these acts are local, so adding an ACME server or an anchor here is allowed. The terminal screens note's rule that the setup screen writes node settings only widens to include Manage certificates acts at the console.
- **`kelva console`, Certificates pane,** read only: each register row with days left, its source and last renewal result, the profile and the drift count, and each BACnet/SC network's negotiated group. The Updates pane of `releases-and-channels.md` sits beside it.
- **`kelva certs doctor`,** a plain command with JSON output: walks the listener chain, clock trust, revocation list freshness, the ACME server's reachability and, for each BACnet/SC network, the connection doctor from rusty-bacnet (#3148), each with a typed hint.
- **Trust kit.** One download from the setup page and `kelva certs trust-kit`: the node authority, and the site root where the listener is site-issued, as `.cer` for Windows, `.pem` for macOS and Linux, a `.mobileconfig` profile for iPhone and iPad and `.crt` for Android, with a QR code page and one page of steps per platform carrying the fingerprint to compare. It never holds a key or a secret. The guide adds a page on pushing the root through a device management system.

## Rights and origin

Nothing new beyond the source and the ACME server. Manage certificates covers adding and removing an ACME server, its profile and asking for a renewal; Manage secrets covers its external account binding key. Agents read and explain the register, the profile drift and the doctor's result; they hold neither right.

| Act | Remote | Site network | Console |
| --- | --- | --- | --- |
| Add an ACME server (adds trust) | No: refused with `setting.remote_cannot_widen` | Yes, with a reason | Yes |
| Remove an ACME server, renew now | Yes, with a fresh second factor | Yes | Yes |
| Apply a crypto profile | As each value it changes: tightening only from a remote session | Yes | Yes |
| Read the register, the doctor, the profile drift | Yes | Yes | Yes |

## Testing

- ACME against a test server in the bench: a server that floods, stalls, sends a chain for other names, a chain to an untrusted anchor, a life past the ceiling, or a renewal window in the past; each ends in a typed refusal with the old certificate kept.
- `tls-alpn-01`: the challenge certificate is served only for `acme-tls/1` and only while an order is open; a node restart mid-order resumes or abandons the order, never serves the challenge to a browser.
- Remote add of an ACME server is refused; remote removal works with a fresh second factor.
- Profiles: `Post-quantum strict` on a hub reporting a classical group leaves that network on `prefer-hybrid` and lists it; the drift list matches the settings.
- Authority console: snapshot tests at 80 by 24 and wide; an enrolment with one wrong fingerprint group is refused; a round where one node is unreachable, one stalls and one returns a held reply finishes the rest and reports each.
- Every screen and its plain twin show the same facts.

## Phasing

| Milestone | Work | Lands on |
| --- | --- | --- |
| v0.4 Serve | Key register gains `source` and the `acme account` purpose | AIO-578 |
| v0.7 Commission | `kelva certs doctor` beside the `diag` group | New |
| v0.12 First release | ACME client for the listener | New |
| v0.12 First release | Crypto profiles, drift and the what-stops-strict list | New; amends AIO-549, AIO-278 |
| v0.12 First release | `kelva authority` console, rounds and the hand-renewed choice | Amends AIO-579 |
| v0.12 First release | Certificates step, Certificates pane, trust kit | Amends AIO-390, AIO-391, AIO-580 |
| After the first release | BACME client, `kelva authority serve` as a BACME server for the CA | Not cut |

## Options rejected

| Option | Why not |
| --- | --- |
| A CA server inside Kelva before BACME is published | A large security-critical surface that existing online CAs and the coming annex already cover |
| `http-01` challenges | Need port 80; the floor forbids plain HTTP |
| A profile as a floor the node enforces | Takes settings away from integrators; the posture view makes drift visible instead |
| One root across an integrator's sites | One leak would let an attacker pose as every site |
| An age plugin keeping the authority key on a hardware token | Today's tokens are classical, which would undo the post-quantum recovery copy |
| SCEP or EST on the node | SCEP is classical only; ACME and BACME cover both jobs |

## Owner decisions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Should the node renew its listener certificate by ACME from the first release? | Yes, against any ACME server, `tls-alpn-01`, renewal information; adding a server is local only | Decided 2026-12-20, as recommended |
| 2 | Should named crypto profiles carry post-quantum settings across a deployment? | Yes: `Standard` and `Post-quantum strict`, signed into enrolment, applied as a draft, drift on the posture view, not a floor | Decided 2026-12-20, as recommended |
| 3 | Should setup offer a one-year life for sites renewed by hand? | Yes, as a named choice with a posture row; the default stays 90 days | Decided 2026-12-20, as recommended |
| 4 | Should one `kelva authority` install manage many sites? | Yes: one directory and one root per site, one console, renewal rounds | Decided 2026-12-20, as recommended |
| 5 | Should issuance be offered as a hosted service? | Kept outside this repository | Decided 2026-12-20; the detail is kept outside this repository |

## Sources

- kelva `development` at 6becb91: [certificates-and-keys.md](certificates-and-keys.md), [node-lifecycle-security.md](node-lifecycle-security.md), [terminal-screens.md](terminal-screens.md), [settings-and-rights.md](settings-and-rights.md), [remote-administration.md](remote-administration.md), [site-link.md](site-link.md), [node-updater.md](node-updater.md), [troubleshooting-toolbox.md](troubleshooting-toolbox.md).
- [RFC 8555](https://datatracker.ietf.org/doc/html/rfc8555) (ACME), [RFC 8737](https://datatracker.ietf.org/doc/html/rfc8737) (`tls-alpn-01`), [RFC 9773](https://rfc-editor.org/rfc/rfc9773) (renewal information), [draft-ietf-acme-device-attest-10](https://datatracker.ietf.org/doc/html/draft-ietf-acme-device-attest-10); Let's Encrypt's [note on renewal information](https://letsencrypt.org/2026/03/17/acme-renewal-information-ari) (2026-03-17).
- `instant-acme` 0.8.6 source, read for renewal information, profiles and the HTTP client trait; crates.io versions on 2026-12-20 (`ratatui` 0.30.2, `tui-qrcode` 0.2.7, `rcgen` 0.14.12, `rustls` 0.23.49).
- BACnet addendum 135-2024dd public review draft, as summarised in [certificates-and-keys.md](certificates-and-keys.md); not reproduced.

Not checked: how BMS hubs behave under `hybrid-required`; whether every common online CA offers renewal information. No crate here was built or tried.
