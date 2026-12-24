# Design note: certificate setup and renewal tooling (AIO-785)

Status: accepted by the owner on 2026-12-20, with all five owner questions answered as recommended (see Owner decisions). Design only: nothing here is built or measured, and every figure is a starting value. Tracked on AIO-785. The build lead's first review (2026-12-20) settled five conflicts with [certificates-and-keys.md](certificates-and-keys.md) and added the source change rule, the ACME client's bounds and egress, the threat rows and the register entries. Two of its rulings narrow owner answer 1: ACME challenges only from servers on the site network, and no site ACME server without an external account binding key. No other answer changed.

This note builds on [certificates-and-keys.md](certificates-and-keys.md) (AIO-576) and amends it in four places, each listed under "Amendments to the accepted notes": ACME for the listener moves in from “after the first release”, on the site network only (planned then for v0.12, at v0.15 Integrate since 2026-12-22 with the rest of this note's build, `kelva certs doctor` apart; “Phasing”); a hand-renewed site's BACnet/SC leaves live a year; enrolment compares the whole fingerprint; a renewal round signs one site's batches together after one review of the list; and the listener's source and profile chosen at console setup wait for the first Administrator. The offline site authority, the separate BACnet/SC issuing CA, 90-day node-issued and SC lives, revocation lists, the key register and the origin rules stand. It shares one `kelva` binary and one terminal shell with the release tooling of `releases-and-channels.md`.

## Summary

Certificates get easy when a person makes three choices once and the tools carry them from then on: where each certificate comes from, which crypto profile the site follows, and who renews.

1. **The node is an ACME client for its listener** (RFC 8555, with renewal information from RFC 9773) from v0.15, against an ACME server that reaches the node on the site network. It answers `tls-alpn-01` on port 443, so it needs no port 80 and no DNS credential (owner question 1). A hosted ACME server waits for the DNS challenge or device attestation, both after the first release.
2. **Named crypto profiles align post-quantum settings across a deployment:** `Standard`, the default on every node, and `Post-quantum strict`. In plain terms: **post-quantum key exchange, classical certificates**, until question 5 of the certificates note turns ML-DSA on (the owner confirmed this on 2026-12-20). Enrolment carries the profile; the node proposes it as a draft; the posture view shows every value that differs and what still stops strict (owner question 2).
3. **A hand-renewed choice** for sites with no network path to any issuer: one-year authority-issued BACnet/SC leaves, kept visible on the posture view. 90 days stays the default for SC leaves (owner question 3).
4. **`kelva authority` gets a terminal console on the laptop** that holds many sites, each with its own root and passphrase, and runs a renewal round for one site at a time (owner question 4).
5. **The node's screens gain certificates:** a step in `kelva setup`, a pane in `kelva console`, `kelva certs doctor`, a trust kit and a BACnet/SC enrolment kit. Every screen has its plain twin.

## Amendments to the accepted notes

| Note | Was | Now |
| --- | --- | --- |
| [certificates-and-keys.md](certificates-and-keys.md), [node-lifecycle-security.md](node-lifecycle-security.md) | ACME for the listener after the first release, by DNS challenge | ACME with `tls-alpn-01` at v0.15, only against a server that reaches the node on the site network (owner question 1); the DNS challenge still after the first release |
| [certificates-and-keys.md](certificates-and-keys.md), "Lifecycle" | BACnet/SC operational certificate: 90 days, ceiling 398 | Unchanged by default; a site set to hand-renewed issues one-year SC leaves, batch ready 60 days before the end (owner question 3). The site-issued listener certificate keeps its one year |
| [certificates-and-keys.md](certificates-and-keys.md), `kelva authority enrol` | The person compares the signing key fingerprints | Kept, and made exact: the whole SHA-256 fingerprint of each key is compared, as a word list or by scanning the node console's QR code, never a short excerpt |
| [certificates-and-keys.md](certificates-and-keys.md), `kelva authority sign` (questions 3 and 7) | The person approves each request | In a renewal round, the person reviews the whole list of one site's requests and approves renewals that keep their names as one list; any request that is new or changes names is approved on its own row. Site keys are never unlocked while the tool talks to a node |

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| The site authority runs offline on a laptop; the node never signs for other devices ([certificates-and-keys.md](certificates-and-keys.md), question 3) | Kept. An ACME server is another party; the node is only ever its client. Kelva ships no online CA server before BACnet's automated enrolment annex is published |
| Every chain must reach an anchor already trusted for its purpose; adding trust is local only (same note; [remote-administration.md](remote-administration.md)) | Applied to every source below; adding an ACME server counts as adding trust |
| Batch and CA interchange archive enrolment at v0.15; network enrolment after the first release (question 7) | Unchanged. The renewal round makes the batch path quicker |
| Certificates and cryptography is a safety group with fixed floors ([settings-and-rights.md](settings-and-rights.md)) | A crypto profile is only a set of values for that group |
| No inbound path from the internet ([threat-model.md](threat-model.md), L1 and its adversary `K5`) | Rules out `tls-alpn-01` from a hosted server |
| No plain HTTP (fixed floor) | Rules out `http-01` |
| Terminal screens: plain twin, no equipment writes, 80 by 24, field text cleaned again ([terminal-screens.md](terminal-screens.md)) | Every screen here follows them. Rule 1 needs no change for this note: the setup step records pending choices and makes no key, anchor or secret |
| Releases signed with Sigstore and checked by `kelva-updater`, which holds none of the node's keys or certificates ([node-updater.md](node-updater.md)) | Certificates never touch the updater |

## Certificate sources

Each purpose in the key register names one **certificate source**, and one renewal loop in the node serves every source. The register gains a `source` field. Every renewal makes a new key.

| Source | Purposes | Renews | Person needed |
| --- | --- | --- | --- |
| Node authority (default, decided) | Listener | At half its life, automatically | Never after the first trust |
| ACME server on the site network (owner question 1) | Listener | Inside the server's renewal window; with a third of the life left where the server gives none | Once, to add the server locally |
| Site authority by signing batch (decided) | Listener, each BACnet/SC network, field SC devices, the log client certificate (listener issuing CA, client-authentication use only; AIO-837) | Batch ready 45 days before the end (60 when hand-renewed) | Every renewal; remote allowed with a fresh second factor |
| Outside authority by hand (decided) | Listener, BACnet/SC | Request ready 45 days before the end | Every renewal |
| Automated enrolment annex server (after the first release) | BACnet/SC | As the server answers | Once, to add the server and its API key locally |
| A person, by hand (after the first release) | `sc hub peer`: an enrolled peer's trusted key digests on a hosted SC network ([sc-integration-hub.md](sc-integration-hub.md)) | Never: no renewal loop. The peer's own authority renews its leaf, and a person adds the new digest before the old one ends | Every change, locally to add |

**Changing a source.** A purpose always has a source. Removing an ACME server that a purpose uses is refused with `certificate_source_in_use`. It takes two acts: the new source first, which waits for its confirmation, and then the removal, an authority change that counts at once and that no undo brings back. A change of source is a reachability change under the confirm window, so a bad change reverts. Moving to a source that is already trusted (the node authority, or an ACME server already added) is allowed remotely with a fresh second factor; moving to one that adds trust is local only. A failed renewal never falls back to another source by itself.

**Renewal waits for a trusted clock**, as every certificate check does ([certificates-and-keys.md](certificates-and-keys.md), "Clock").

## ACME for the listener

**Adding a server.** An Administrator, at the console or on the site network, gives the server's directory URL; the anchor its certificates chain to (already trusted for the listener, or added in the same local act); the identifiers to order, chosen from the names and addresses the node owns (the person picks what the server will accept, so an order is not refused for a local name); an external account binding key, required, held as a secret under Manage secrets (an add without one is refused with `certificate_acme_eab_required`, so a spoofer on the site network needs an account the CA's operator issued); and an optional ACME profile name. Adding a server is marked as widening remote reach, so a remote add is refused with `setting_remote_cannot_widen` ([settings-and-rights.md](settings-and-rights.md), case 71).

**Which servers.** Only a server that reaches the node on the site network, because the challenge is a connection in to the node and nothing comes in from the internet. That is an online CA the site already runs, or one an integrator sets up on a small box at the site with its issuing CA signed by `kelva authority`'s root (the guide shows how). The guide also requires a per-account allow list of names on that CA, because of threat H15 below. A hosted server waits for the DNS challenge or device attestation, after the first release.

**Port.** `tls-alpn-01` is checked on port 443 (RFC 8737). A node whose listener is on another port cannot use this source, and the add is refused with `certificate_acme_port`.

**The account key.** A new key register purpose, `acme account`: ECDSA P-256, because ACME's request signatures have no post-quantum algorithm yet. It is stored like every key, under the data key. It signs ACME requests only, never a certificate. An Administrator rotates it by an ACME key change (RFC 8555, section 7.3.5); it is dropped when the server is removed. With the site link the relay-name certificate has an authority of its own, and so an account key of its own, which is dropped when the pairing ends ([site-link.md](site-link.md)).

**Orders.** One order in flight at a time. The listener answers `tls-alpn-01` from a separate certificate resolver that serves only the `acme-tls/1` protocol and only while an order is open; every other handshake gets the listener certificate. The new key and the order URL are kept in the store; after a restart the node polls the open order once, finishes it if it is valid and abandons it otherwise, and the next order makes a new key. The issued chain is checked like a signing batch reply (key, identifiers, purpose, anchor, life no longer than 398 days), recorded in the register and swapped in under the reachability confirm window. "Renew now" is limited to one request in 10 minutes and 5 a day, so remote use cannot spend the server's duplicate-certificate limit.

**Timing.** The node asks the server's renewal information endpoint for its window and renews at a random moment inside it. A window that has already begun or passed means renew now (RFC 9773): authorities use it before a mass revocation. Renewal information is polled again at the server's `Retry-After`, clamped to between 1 hour and 24 hours, so a window moved earlier is seen. Where the server has none, the node renews with a third of the life left. A failed order retries with backoff from 1 minute to 6 hours, with jitter.

**Alarms.** ACME lives can be short (public lives are falling towards 47 days, and 6-day profiles exist), so ACME-sourced certificates alarm against their own life: Low once the renewal point has passed without success, Medium with a tenth of the life left (at least one day). The 30 and 7 day alarms stay for other sources.

**Egress and bounds.** Every answer from the server is hostile input. The client goes through the node's egress guard ([threat-model.md](threat-model.md), F6, test S6) with the server's host allowed. Every URL the server returns must share the directory's origin; redirects are not followed; an order may carry no more authorizations than identifiers; an order is abandoned after 20 polls or 10 minutes; `Retry-After` on an order is clamped to between 1 second and 60 seconds. Each JSON answer or chain is refused past 64 KiB and each call past 30 seconds, with a typed error. The client is `instant-acme` (0.8.6, Apache-2.0, on rustls and aws-lc-rs), which has `tls-alpn-01`, external account binding, renewal information and profiles; its HTTP client is a trait, so the node supplies one that enforces these bounds and the egress guard.

**An expired ACME certificate.** At the console, `kelva certs listener renew` asks the server now, and `kelva certs listener source node-authority` switches back to the node authority, whose certificate phones that trusted it still accept. `kelva certs listener reissue` stays for a node-issued certificate only, because browsers that trust only the ACME chain would refuse it.

## Crypto profiles

A profile is a named set of values for the Certificates and cryptography settings group, nothing more (owner question 2). **`Standard` is the default on every node**, enrolled or not: its values are the register's defaults, so a node that was never enrolled follows it from first boot, and the posture view measures drift against it. Kelva's default is **post-quantum key exchange, classical certificates**: hybrid X25519MLKEM768 first on every TLS surface, ECDSA certificates, until question 5 of the certificates note makes ML-DSA the default (owner, 2026-12-20, on the build lead's review).

| Setting | `Standard` (default) | `Post-quantum strict` |
| --- | --- | --- |
| Listener key exchange | `prefer-hybrid` | `hybrid-required`. Before it is applied, the draft shows the listener's classical session share over 7 days, since classical-only clients, such as a BMS reading the Haystack view, would be refused |
| TLS 1.2 on the listener | Off | Off |
| Each BACnet/SC network's key exchange | `prefer-hybrid` | `hybrid-required` where the hub's session report shows a hybrid group when the draft is made (the existing precondition); other networks stay `prefer-hybrid` and are listed. The node never moves a network later by itself |
| BACnet/SC authentication | `any-supported` | `ml-dsa-required` only on networks that also get `hybrid-required` and whose devices all qualify for the ML-DSA hierarchy, so the floor is never hit; others unchanged and listed |
| Outbound clients | `prefer-hybrid` | `prefer-hybrid`; every server that negotiated a classical group is listed on the posture view |
| A hub the node hosts ([sc-integration-hub.md](sc-integration-hub.md)) | `prefer-hybrid` | `hybrid-required` only once every enrolled peer's session shows a hybrid group; listed otherwise |
| Hierarchy for a new SC network in `kelva authority` | ECDSA | The all-ML-DSA hierarchy where the network qualifies |

- **How a profile travels.** `kelva authority init` records the site's profile and the hand-renewed choice. Each signing batch reply carries them in a small statement (at most 4 KiB) signed by the site root under a separate signing context, `kelva site statement`, so the signature can never be taken for a certificate or a revocation list. The site root comes in the same reply. The node accepts it only if the issuing CAs it already trusts chain to it, uses it only to check the statement under that signing context, and never makes it a trust anchor for any purpose, so an SC-only node holds it the same way. Neither issuing CA can steer the Certificates group, and a leaked BACnet/SC issuing CA key cannot pose as anything else (AIO-837). The node turns it into a settings draft, or two where it changes the listener ([configuration-identity.md](configuration-identity.md), "The confirm window"), that an Administrator publishes; nothing changes without that step. A site with no authority picks the profile on the web page. Any value can be changed later, within the floors.
- **Drift.** The posture view (AIO-278) shows the profile name, every value that differs from it, and a **what stops strict** list built from session reports: each hub, device and outbound server still on a classical group or certificate. `kelva crypto report --profile` gives the same list as JSON.
- **Not a floor.** Integrators keep the settings; the profile records what the site meant and the posture view shows where it falls short.

## The `kelva authority` console

The authority is the same `kelva` binary that ships in the laptop archive ([releases-and-channels.md](releases-and-channels.md)). It holds one directory per site, each with its own root, passphrase and recovery copy (owner question 4); roots are never shared between sites, so one leak cannot pose as every site. A node is enrolled in one site directory only, and a batch is matched to that site by the node's id and both signing keys.

| Screen | Shows and does |
| --- | --- |
| Sites | Every site directory: profile, hand-renewed or not, nodes enrolled, next certificate due, the oldest revocation list's next update, and a badge when a batch waits |
| Init | Profile and hand-renewed choices, optional name constraints for the listener issuing CA, passphrase twice, the recovery copy, then the root and issuing CA fingerprints as word lists |
| Enrol | The node's two signing key fingerprints, compared whole: the person scans the QR code on the node's console, or reads the full fingerprint as a word list (each word carries 11 bits, so 24 words cover a 256-bit digest) against the console or the recovery sheet. Anything short of a whole match refuses the enrolment |
| Sign | One row per request: purpose, subject, names, algorithm, and whether it keeps the names of the certificate it replaces |
| Round | The renewal round for one site, below |
| Rollover | The two-slot BACnet/SC rollover as a checklist: every device that holds the old CA, ticked as session reports show the new one. For the listener issuing CA's successor, a reminder that phones holding the old CA need a fresh trust kit |

**A renewal round** is one site at a time, in three phases.

1. **Fetch, keys locked.** The person signs in to each of the site's nodes (remote with a fresh second factor, as the origin rules say); the tool takes each due batch, checks its bounds and both node signatures, and writes it into the site directory.
2. **Sign, offline.** The tool asks the person to disconnect the laptop and shows the whole list. Renewals that keep their names can be approved as one list; a request that is new or changes names is approved on its own row. The site's passphrase unlocks the keys for this phase only, and they are locked again when it ends.
3. **Return, keys locked.** The tool sends each reply back and shows per node: installed, or held for a local trust add.

A node that is unreachable or stalls is left for the next round; the rest finish. Every screen has a plain twin with JSON output (`kelva authority sites --json`, `kelva authority round --plain`).

## Hand-renewed sites

90 days stays the default for SC leaves. When `kelva authority init` or the web page is told that a site has no network path to any issuer and is renewed on visits, it offers **hand-renewed** (owner question 3): authority-issued BACnet/SC leaves live one year and the batch is ready 60 days before the end; the site-issued listener certificate already lives a year. The posture view keeps a row, "hand-renewed: certificates live a year", and threat row B11 records that a revoked SC device can stay valid up to a year where the stack checks no revocation list. These are setting values under the 398-day ceiling, carried in the same statement as the profile.

## On the node

- **`kelva setup`, certificates step.** After interface roles and the Version step ([releases-and-channels.md](releases-and-channels.md)): the person picks the listener's source (node authority, an ACME server, or a site authority) and the profile, and sees the hand-renewed choice. Setup records them as pending and makes no key, anchor or secret, because no account exists yet. The listener starts on the node authority, as decided, and the address, code, fingerprint and QR code follow. On the web page, the first Administrator sees the pending choices and confirms them, adding the ACME server, anchor or secret there.
- **`kelva console`, Certificates pane,** read only: each register row with days left, its source and last renewal result, the profile and drift count, and each BACnet/SC network's negotiated group. The Updates pane of `releases-and-channels.md` sits beside it.
- **`kelva certs doctor`,** a plain command with JSON output: walks the listener chain, clock trust and revocation list freshness, each with a typed hint. At v0.15 it gains the ACME server's reachability and renewal window (AIO-789) and, for each BACnet/SC network, the connection doctor from rusty-bacnet (#3148; AIO-277). On the box it connects over the console socket; from a laptop it pins the node authority or the listener key by fingerprint, so a broken or expired listener certificate does not stop it.
- **Trust kit.** One download from the setup page and `kelva certs trust-kit`: the anchor the active listener chains to (the node authority, the site's listener issuing CA, or the ACME server's anchor) as `.cer` for Windows, `.pem` for macOS and Linux, a `.mobileconfig` profile for iPhone and iPad and `.crt` for Android, with one page of steps per platform. The kit never holds a key or a secret. Where it installs the site's listener issuing CA, its steps say that the CA gets a successor at 4 years and every phone must install the new one then; the authority's Rollover screen says the same and offers a fresh kit. Its own pages carry no fingerprint to trust: each step tells the person to compare the installed anchor's fingerprint with the node's console, the recovery sheet or the setup QR code, since a kit swapped in transit could carry a matching page. Where the anchor is not name-constrained (the site's listener issuing CA, or an outside CA), the kit warns that a phone that trusts it trusts that CA for every name; `kelva authority init` offers name constraints on the listener issuing CA when the site gives its domain suffix and address ranges.
- **BACnet/SC enrolment kit,** `kelva certs sc-kit <network>`: the hub's URI and failover, the node's signing request for the BMS's own SC authority (the default path), or on the site authority path the BACnet/SC issuing CA for a free issuer slot, plus fingerprints to compare out of band. Public material only. A hub the node hosts ([sc-integration-hub.md](sc-integration-hub.md)) uses the same kit; its enrolled peers are a key register purpose of their own, `sc hub peer`, enrolled by Device UUID, VMACs and up to two leaf digests (trusted key digests in the certificates note's sense: they add trust), added locally like a trust anchor and removable remotely.

## Rights and origin

Manage certificates covers adding and removing an ACME server, changing a purpose's source, renew now and the account key's rotation, as the rights register defines it; applying a profile's draft is a settings publish, which needs Change settings for the Certificates group and Administer access; Manage secrets covers the external account binding key. Agents read and explain the register, the profile drift and the doctor's result; they hold neither right.

| Act | Remote | Site network | Console |
| --- | --- | --- | --- |
| Add an ACME server (adds trust) | No: `setting_remote_cannot_widen` (case 71) | Yes, with a reason | Yes |
| Change a purpose's source to one already trusted | Yes, with a fresh second factor, under the confirm window | Yes | Yes |
| Remove an ACME server | Yes, once another source is confirmed for every purpose that used it (case 72) | Same | Same |
| Renew now | Yes, with a fresh second factor, rate limited | Yes | Yes |
| Apply a crypto profile's draft | As each value it changes: tightening only from a remote session | Yes | Yes |
| Read the register, the doctor, the profile drift | Yes | Yes | Yes |

## Threats

Rows for [threat-model.md](threat-model.md):

| Row | Threat | Mitigation |
| --- | --- | --- |
| H15 | Another account holder at a site-local ACME CA without per-account name limits, who can also answer for the node's name on the site network (ARP or DNS spoofing, adversary K2), passes `tls-alpn-01` and gets a certificate for the node's names that browsers trusting that CA accept | The node refuses a site ACME server without an external account binding key, so a spoofer needs an account the CA's operator issued; the guide requires a per-account name allow list on the CA; device attestation is the later fix. This is the residual, within owner answer 1 (an opt-in, local act) |
| H16 | A hostile or compromised ACME server turns the client inward (signed requests to controllers), stalls it or floods it | Egress guard, same-origin URLs, no redirects, authorization and poll caps, clamped `Retry-After`, size and time bounds (test S6 extended) |
| H17 | One laptop holds many sites' roots, and the `kelva` binary on it updates itself from the internet: a compromised release can copy every site key unlocked in a round and send it on the next connection | The control is release verification as `releases-and-channels.md` says. One root and passphrase per site limits a round to one site. Offline signing protects only against capture over the network during the round, not against a compromised binary. A hardware token for roots after the first release |
| H4, extended | A site's listener issuing CA, pushed to phones by the trust kit, is not name-constrained, so its holder can intercept any site for those phones | Kit warning; name constraints offered at `kelva authority init` |
| H14, extended | Many sites on one laptop | As H17 |
| B11, extended | Hand-renewed one-year SC leaves | Posture row; revocation lists once the stack accepts them |

## Testing

- A site ACME server added without an external account binding key is refused (`certificate_acme_eab_required`).
- ACME against a test server in the bench: a server that floods, stalls, sends a chain for other names or to an untrusted anchor, a life past the ceiling, URLs on another origin or a private address, a redirect, more authorizations than identifiers, an order that never leaves processing, a `Retry-After` of 0 or of a year; each ends in a typed refusal with the old certificate kept. A renewal window in the past renews at once.
- `tls-alpn-01`: the challenge certificate is served only for `acme-tls/1` and only while an order is open; a restart mid-order polls once, then finishes or abandons. A listener not on port 443 refuses the add.
- Origin: remote add refused (case 71); removing a source in use refused, also while the new source waits for its confirmation (case 72); a bad source change reverts at the end of the confirm window.
- Profiles: `Standard` is what an unenrolled node reports; strict on a hub reporting a classical group leaves that network on `prefer-hybrid` and without `ml-dsa-required`, and lists it; the drift list matches the settings.
- Authority console: snapshot tests at 80 by 24 and wide; an enrolment with any fingerprint difference is refused; a round where one node is unreachable, one stalls and one returns a held reply finishes the rest and reports each; site keys are locked in the fetch and return phases.
- Every screen and its plain twin show the same facts.

## Phasing

| Milestone | Work | Lands on |
| --- | --- | --- |
| v0.4 Serve | Key register gains `source`, the `acme account` purpose and the `sc hub peer` purpose | AIO-578 |
| v0.7 Diagnose | `kelva certs doctor` beside the `diag` group, without its ACME and BACnet/SC checks, which come at v0.15 with AIO-789 and AIO-277 | AIO-791 |
| v0.13 Link | The first ACME client, for the relay name only, with a DNS challenge that the relay answers ([site-link.md](site-link.md)) | AIO-381 |
| v0.15 Integrate | ACME for the listener, on that client | AIO-789 |
| v0.15 Integrate | Crypto profiles, drift and the what-stops-strict list | AIO-790; amends AIO-549, AIO-278 |
| v0.15 Integrate | `kelva authority` console, rounds and the hand-renewed choice | Amends AIO-579 |
| v0.15 Integrate | Certificates step, Certificates pane, trust kit, SC enrolment kit, beside the sources they offer | AIO-580; adds to the screens AIO-390 and AIO-391 ship at v0.12, where the console shows the listener's certificate and its days left |
| After the first release | DNS challenge for the listener's own names; device attestation; the automated enrolment annex client and `kelva authority serve` as its pass-through server | Not cut |

## Options rejected

| Option | Why not |
| --- | --- |
| A CA server inside Kelva before the automated enrolment annex is published | A large security-critical surface that existing online CAs and the coming annex already cover |
| `http-01` challenges | Need port 80; the floor forbids plain HTTP |
| `tls-alpn-01` from a hosted server | Needs an inbound path from the internet, which the node never has |
| A profile as a floor the node enforces | Takes settings away from integrators; the posture view makes drift visible instead |
| One root across an integrator's sites | One leak would let an attacker pose as every site |
| An age plugin keeping the authority key on a hardware token now | Today's tokens are classical, which would undo the post-quantum recovery copy. A token for the root stays planned after the first release (H14), once one holds the hierarchy's algorithms |
| Comparing a short excerpt of a fingerprint | A key search can match a few words of a fingerprint in minutes |
| SCEP or EST on the node | SCEP is classical only; ACME and the annex cover both jobs |
| Cloud issuance in this repository | Owner answer 5 keeps hosted issuance out of the open single-site product; a site may point the node at any ACME server it chooses |

## Owner decisions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Should the node renew its listener certificate by ACME from the first release? | Yes, against any ACME server, `tls-alpn-01`, renewal information; adding a server is local only | Decided 2026-12-20, as recommended. Narrowed by the build lead's review: only servers that reach the node on the site network, and an external account binding key required. At v0.15 since 2026-12-22, after the first release |
| 2 | Should named crypto profiles carry post-quantum settings across a deployment? | Yes: `Standard` and `Post-quantum strict`, carried in enrolment, applied as a draft, drift on the posture view, not a floor | Decided 2026-12-20, as recommended |
| 3 | Should setup offer a one-year life for sites renewed by hand? | Yes, as a named choice with a posture row; the default stays 90 days | Decided 2026-12-20, as recommended |
| 4 | Should one `kelva authority` install manage many sites? | Yes: one directory and one root per site, one console, renewal rounds | Decided 2026-12-20, as recommended |
| 5 | Should issuance be offered as a hosted service? | Kept outside this repository | Decided 2026-12-20; the detail is kept outside this repository |

## Sources

- kelva `development` at 6becb91: [certificates-and-keys.md](certificates-and-keys.md), [node-lifecycle-security.md](node-lifecycle-security.md), [configuration-identity.md](configuration-identity.md), [terminal-screens.md](terminal-screens.md), [settings-and-rights.md](settings-and-rights.md), [remote-administration.md](remote-administration.md), [site-link.md](site-link.md), [node-updater.md](node-updater.md), [threat-model.md](threat-model.md), [troubleshooting-toolbox.md](troubleshooting-toolbox.md).
- [RFC 8555](https://datatracker.ietf.org/doc/html/rfc8555) (ACME), [RFC 8737](https://datatracker.ietf.org/doc/html/rfc8737) (`tls-alpn-01`), [RFC 9773](https://rfc-editor.org/rfc/rfc9773) (renewal information), [draft-ietf-acme-device-attest-10](https://datatracker.ietf.org/doc/html/draft-ietf-acme-device-attest-10); Let's Encrypt's [note on renewal information](https://letsencrypt.org/2026/03/17/acme-renewal-information-ari) (2026-03-17).
- `instant-acme` 0.8.6 source, read for renewal information, profiles and the HTTP client trait; crates.io versions on 2026-12-20 (`ratatui` 0.30.2, `tui-qrcode` 0.2.7, `rcgen` 0.14.12, `rustls` 0.23.49).
- BACnet addendum 135-2024dd public review draft, as summarised in [certificates-and-keys.md](certificates-and-keys.md); not reproduced.

Not checked: how BMS hubs behave under `hybrid-required`; whether every common online CA offers renewal information and per-account name allow lists. No crate here was built or tried.
