# Kelva design note: certificates, keys and post-quantum readiness (AIO-576)

Status: accepted by the owner on 2026-12-20, with all eight owner questions answered as recommended (see Owner decisions). Design only: nothing here is built or measured. Tracked on AIO-576. It extends the node lifecycle and platform security note (AIO-177) and changes three of its decisions: the HTTPS listener is TLS 1.3 only by default, the node signing key becomes a pair, and the offline authority command gets a defined hierarchy. It also names the recipient type of the backup bundle that the configuration note (AIO-17) left open. The build lead's first review (2026-12-20) added the revocation failure policy, the trust rule for a remote batch import, the input bounds and the recovery path for an expired listener certificate; none changed an owner decision.

**Amended 2026-12-20 by [certificate-tooling.md](certificate-tooling.md)** (AIO-785, owner): ACME with `tls-alpn-01` for the listener at v0.17, only against a server on the site network (the DNS challenge stays after the first release); a hand-renewed site issues one-year BACnet/SC leaves; `kelva authority enrol` compares each signing key's whole fingerprint, as a word list or QR code; a renewal round signs one site's batches after one review of the list, with keys unlocked only offline; each purpose names a certificate source; `Standard` is the default crypto profile (post-quantum key exchange, classical certificates). Where the two differ on these points, that note wins.

**Amended after the cross-note pass (design lead, 2026-12-21; AIO-837, AIO-838, AIO-839).** The purpose list and the lifecycle table are the one list of each. The purpose list gains the data key, the site recovery key, `acme account`, `sc hub peer`, web push, archive target and Haystack server; the lifecycle table gains the log client certificate, the hosted hub certificate, the ACME account key, the site link key pair, the web push pair, and one row each for `sc hub peer` digests and trusted key digests. The log client certificate comes from the listener issuing CA with client-authentication use only. The site statement is signed by the site root, so neither issuing CA can steer the Certificates group. A pin narrows trust and a trusted key digest adds it; log destinations use `kd_` rows. One table lists what the node signing pair signs; device backups are kept with a digest and never signed.

## Summary

Kelva is post-quantum ready for confidentiality in the first release and prepared for post-quantum authentication without switching it on. A large quantum computer would break the elliptic-curve and RSA mathematics behind key exchange and signatures, not AES or the hashes. Two risks follow. **Record now, decrypt later** applies today to anything encrypted with a classical key exchange that must stay secret for years. **Forge later** applies only once such a computer exists, to signatures still trusted then. NIST IR 8547 (final, 2026-10-27) deprecates the classical algorithms after 2030 and disallows them after 2035, inside the life of a building controller.

1. **Hybrid key exchange everywhere Kelva speaks TLS** (X25519MLKEM768 first, classical groups kept for peers without it), from one crypto policy with the lists spelled out. The HTTPS listener is TLS 1.3 only by default; TLS 1.2 is an off setting (owner question 1).
2. **Backup bundles only to age's hybrid recipient** (ML-KEM-768 with X25519). The recovery key is a post-quantum identity (owner question 2).
3. **One site chain, never one certificate for two jobs.** An offline site authority (`kelva authority`, on a laptop) holds a root and one issuing CA per job: listener and BACnet/SC. The node keeps its own small authority for its listener and never signs for other devices (owner question 3).
4. **Long-lived documents signed twice,** with Ed25519 and ML-DSA-65, both checked (owner question 4).
5. **Post-quantum authentication prepared, not default.** ECDSA certificates stay the default, as BACnet/SC's required profile and today's phones need (owner question 5).
6. **Short lives plus revocation lists** from the authority (owner question 6).
7. **The authority enrols the site's other BACnet/SC devices** by signing batch at v0.17 (owner question 7).
8. **A key register, a Manage certificates right, a safety settings group** and fixed floors; remote rules as the remote administration note sets them (owner question 8).

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| The node makes a name-constrained authority at first boot that signs only its listener certificate; a phone trusts it once by QR code (AIO-177, question 2) | Unchanged. This note adds its rotation and the life of the certificates it issues |
| The node as a certificate authority for other devices was rejected (AIO-177) | Kept. The site authority runs on a laptop, never on the node |
| BACnet/SC at v0.17 (first planned for v0.12) as a node joining the site's hub, certificate from the site's authority by signing request (AIO-177, question 3) | Unchanged. This note defines the authority for sites that have none |
| Every private key is made on the node and never leaves it except wrapped inside a full bundle (AIO-177) | Kept for every key here, including field devices' own keys, which stay on the device. The site-link key alone is in no bundle ([site-link.md](site-link.md)) |
| The data key is sealed to a TPM or held in a root-only file; `kelva keys rotate` at the console (AIO-177, question 6; node-updater.md) | Unchanged |
| Releases signed keylessly with Sigstore (AIO-177, question 4), checked by the updater, not the node ([node-updater.md](node-updater.md)) | Unchanged; the updater takes whatever algorithms its shipped trusted root allows |
| Bundles encrypted with age to a site recovery key held by the owner (AIO-17) | The recipient is age's hybrid post-quantum one |
| One settings register; safety groups; fixed floors; one rights register ([settings-and-rights.md](settings-and-rights.md)) | Certificates and cryptography is a safety group; Manage certificates joins the rights register |
| Remote ceiling: looser changes never from a remote session; console-only acts (owner answers of 2026-12-20 on AIO-560) | Applied below: every looser change in this group is marked in the register as widening remote reach, so `setting_remote_cannot_widen` refuses it remotely ([remote-administration.md](remote-administration.md), [settings-and-rights.md](settings-and-rights.md)) |
| A fault stays inside the part that has it; supervision classes core, service and job ([supervision-recovery.md](supervision-recovery.md)) | A refused or ended BACnet/SC certificate is a link loss for that network only; the core and other networks run on |
| Formats stay at revision 1 until 1.0 | The signing batch and the key register change in place until the first candidate of v0.12; from then the key register freezes with the node store |

## Where the libraries stand (2026-12-20)

- **rustls 0.23.49 on aws-lc-rs 1.20.0** has the hybrid ML-KEM groups (X25519MLKEM768 is RFC 10024) and verifies ML-DSA certificates by default since 0.23.44. It is the one TLS stack for the listener, BACnet/SC and outbound calls, as rusty-bacnet already uses.
- **rcgen 0.14.12** generates, loads from PKCS#8 and signs with ML-DSA-44, -65 and -87 under aws-lc-rs (`KeyPair::try_from`, `from_pkcs8_der_and_sign_algo`; 0.14.11 could not load them). The authority and the node sign with rcgen directly.
- **age 0.13.0** (2026-12-01) has the native hybrid recipient `age::pq`; classical recipients sit behind a `legacy` feature, which is on by default, so the node takes the crate with `default-features = false`.
- **Browsers.** Every current major browser offers X25519MLKEM768 by default. Only one verifies ML-DSA certificates, and only under a privately installed root; phones do not. An ML-DSA listener certificate today would break every phone.
- **rusty-bacnet** (`dev` at f7b6df9): three key exchange policies (`prefer-hybrid` default, `classical-only`, `hybrid-required`) with the lists spelled out; opt-in `ml-dsa-required` authentication that refuses peers with only the standard's required profile; a session report per connection; network certificate steps for an SC port with two issuer slots; no revocation checking.
- **BACnet.** Annex AB's required profile is TLS 1.3 with ECDSA P-256 and secp256r1; more is declared in the PICS. Addendum cs defines a CA interchange archive. Two public review drafts bear on this note (read 2026-12-20; summarised in our own words, clauses cited, nothing copied). Addendum 135-2024de (advisory review until 2027-01-25) adds a second TLS 1.3 profile to clause AB.7.4 with ML-KEM-768 key establishment on its own, not hybrid, and ML-DSA-44 signatures; a Network Port property that selects the signature scheme for on-device signing requests; and ML-DSA-44 as a permitted signature for access tokens (clause 17.4.6). Addendum 135-2024dd (review until 2026-12-28) adds an annex for automated certificate management: a tool working for an authorised installer posts a CA interchange archive over HTTPS with a bearer API key to a server that is the CA or passes through to it, and gets an archive back at once or after human review, by polling.
- **ML-DSA in X.509** is RFC 9881. Composite signatures are still drafts and are not used.

## Risks ranked by what the node holds

| What | Risk | Before this note | Now |
| --- | --- | --- | --- |
| Backup bundle: every secret, the data key, the whole site | Record now, decrypt later, for the site's life | age, recipient unnamed (classical by default) | age hybrid recipient only |
| HTTPS sessions: passwords at sign-in, cookies, site data | Record now, decrypt later | TLS 1.3 and 1.2, groups unnamed | TLS 1.3 only by default, hybrid first |
| BACnet/SC traffic | Record now, decrypt later | rusty-bacnet `prefer-hybrid` | Unchanged, a setting per network |
| Outbound TLS: identity provider, webhooks, Haystack, update checks, log destinations | Record now, decrypt later | Unnamed | Hybrid offered; the server decides |
| Audit chain heads, handover packages, decommission records | Forge later: history rewritten | Ed25519 | Ed25519 and ML-DSA-65 |
| The node's authority on phones; site authority; SC certificates | Forge later: impersonation | ECDSA | Rotation and an ML-DSA path ready |
| Release signatures | Forge later: a forged update | Sigstore, checked by the updater | Unchanged; follows Sigstore's trusted root when it adds post-quantum signatures |
| Data key, secrets table, password hashes | None material | AES-256, TPM seal, Argon2id | Unchanged |

## One crypto policy

One module in the node holds every TLS list, spelled out rather than taken from the library's defaults, which change with the features any crate turns on. It is the one place a rustls or aws-lc-rs upgrade is checked.

| Policy | Groups, in order | Use |
| --- | --- | --- |
| `prefer-hybrid` (default) | X25519MLKEM768, SecP256r1MLKEM768, x25519, secp256r1, secp384r1 | Every surface by default |
| `hybrid-required` | X25519MLKEM768, SecP256r1MLKEM768 | Where both ends are known to offer the hybrid |
| `classical-only` | x25519, secp256r1, secp384r1 | Only for a peer confirmed to mishandle the larger first message |

- **The listener** is TLS 1.3 only by default (owner question 1). TLS 1.2, with AEAD suites only, is a setting that is off; turning it on is a looser change. A rolling count of hybrid and classical sessions is kept.
- **BACnet/SC** uses rusty-bacnet's own policies, one setting per network, and shows the hub's session report as a device fact.
- **Outbound clients** offer `prefer-hybrid`. Nothing lowers a policy after a failed handshake.
- **Suites.** TLS_AES_256_GCM_SHA384, TLS_AES_128_GCM_SHA256 and TLS_CHACHA20_POLY1305_SHA256.
- The policy also holds the algorithm table that computes each key's quantum status: `classical`, `hybrid` or `post-quantum`.

## Trust domains and the chain

Three trust domains, kept apart:

1. **The node authority**, on the node, name-constrained to the node's own names and addresses, which signs only the node's listener certificate (decided).
2. **The site authority**, offline on a laptop with `kelva authority`: a root that signs one issuing CA per job, the **listener issuing CA** and the **BACnet/SC issuing CA**.
3. **Outside authorities** a site already runs, such as its IT department's or the BMS's SC authority, which the node only trusts.

*Diagram: the node authority and its listener certificate on the node; the site root signing the listener and BACnet/SC issuing CAs on a laptop; the BACnet/SC issuing CA in the issuer slot of the node, the hub and the field devices.*

**The same chain, never the same certificate** (owner question 3). BACnet/SC devices check a peer against the CAs in their two issuer slots and, by the standard's default check, expect the leaf to be signed directly by one of them. The BACnet/SC issuing CA goes in slot 1 and slot 2 stays free for rollover. Because devices trust that CA and not the root, a listener certificate can never join the SC network, and a leaked SC key cannot pose as the workspace. The two also differ in content: an SC leaf names the device by its Device UUID and carries both TLS client and server use; a listener certificate names host names and addresses.

A site whose BMS already runs the SC hub and its authority signs the node's request there and needs none of the site authority. A site with none uses `kelva authority`, which then also enrols the hub and the field devices (owner question 7).

After the first release the node may also host an integration hub that a BMS joins (amended 2026-12-20, [sc-integration-hub.md](sc-integration-hub.md)). By default the BMS's own SC authority signs the node's hub request; the hub admits only peers enrolled by Device UUID, VMACs and leaf digests, never every certificate an issuer signed. Each enrolment is one `pe_` row of purpose `sc hub peer`, holding the Device UUID, the VMACs and up to two leaf digests, a prefix in the `kelva-base` register beside `ky_` and `ce_`. On the site authority's path the order is fixed: a person enrols the Device UUID first (a `pe_` row with no digest, which admits nothing), `kelva authority sign` then signs the BMS's request because that UUID is listed, and the person adds the issued leaf's digest locally; the peer is admitted only once a digest is present (AIO-838).

**Two words, two senses** (AIO-838). A **pin** narrows trust: it is an extra requirement on top of a chain, such as a BACnet/SC hub key pin, so more pins is the safer direction, because every pin must match. A **trusted key digest** adds trust: a digest that is accepted in place of an anchor, such as a log destination server's key (`kd_`, [logging.md](logging.md)) or an enrolled peer's leaf digest on a `pe_` row, so adding one is a looser change and local only (settings case 66 for a `kd_` digest, case 75 for a peer digest).

## Lifecycle

Every renewal makes a new key. Lives are first figures, each a setting within the ceiling shown.

| Item | Default algorithm | Life (default, ceiling) | Issued by | Renewal | Rotation and revocation |
| --- | --- | --- | --- | --- | --- |
| Node authority | ECDSA P-256, name-constrained | 10 years | The node at first boot | None | Console only: a new authority beside the old; the setup page shows both QR codes; the listener switches once a person confirms; the old one is kept until it ends |
| Listener certificate, node-issued | ECDSA P-256 | 90 days | Node authority, automatically | At half its life (45 days left), and when an address changes. No confirm window holds it back ([configuration-identity.md](configuration-identity.md), “The confirm window”) | New key each time |
| Listener certificate, site-issued | ECDSA P-256 | 1 year, 398 days | Listener issuing CA, by signing request | Request ready at 45 days left; alarms at 30 and 7 | Swapped live under the reachability confirm window (AIO-470) |
| BACnet/SC operational certificate | ECDSA P-256; ML-DSA-65 on an opt-in hierarchy | 90 days, 398 | BACnet/SC issuing CA, or the BMS's SC authority | Request ready at 45 days left; alarms at 30 and 7 | The network reconnects once, held like a link loss of that network only |
| Site root | ECDSA P-384; ML-DSA-87 on an opt-in hierarchy | 15 years | `kelva authority init` | None | A new root is a re-key done by rollover of the issuing CAs |
| Listener and BACnet/SC issuing CAs | ECDSA P-384 or P-256; ML-DSA-65 | 5 years | The root | Successor at 4 years | BACnet/SC: new CA into the free slot, reissue leaves, remove the old CA |
| Trust anchors | As issued | Theirs | Outside | Alarm 30 days before one ends | Removal any time; addition is a looser change |
| Log client certificate | ECDSA P-256 | 1 year, 398 days | Listener issuing CA, by signing batch, with client-authentication use only ([logging.md](logging.md)) | Request ready at the register's lead time; alarms at 30 and 7 | New key each time |
| Hosted hub certificate (after the first release) | ECDSA P-256 | 90 days, 398 | The BMS's SC authority from the node's request, or the BACnet/SC issuing CA ([sc-integration-hub.md](sc-integration-hub.md)) | As the BACnet/SC operational certificate | Enrolled peers reconnect once |
| ACME account key, one for each server: the listener's, and with the site link the authority of the relay-name certificate | ECDSA P-256 | Until the server is removed; for the relay name, until the pairing ends | The node | None | ACME key change by an Administrator; dropped with the server or the pairing ([certificate-tooling.md](certificate-tooling.md), [site-link.md](site-link.md)) |
| Site link key pair | As [site-link.md](site-link.md) | Until re-paired | The node at pairing | None | Rotating it is a re-pair, bound by a statement of the signing pair |
| Relay-name certificate (with the site link) | ECDSA P-256 | As the public authority issues it, 398 days at most | A public authority, by the DNS challenge that the relay answers ([site-link.md](site-link.md)) | In the authority's renewal window | New key each time; dropped when the pairing ends |
| Relay operator key (with the site link) | Ed25519 and ML-DSA-65; public keys only | Until the pairing ends | The relay's operator; pinned at pairing, on site, against the digest in the pairing code | None | A successor signed by the old key replaces it without a visit; a lost or exposed one is a re-pair ([site-link.md](site-link.md), "The relay list") |
| Web push (VAPID) key pair | ECDSA P-256 | Until rotated | The node when web push is first turned on | None | An Administrator with Manage certificates rotates it, remotely with a fresh second factor. Every browser subscription ends: the workspace asks each browser to register again when it is next opened, and until then alarms reach those people by email and their other routes ([notifications-escalation.md](notifications-escalation.md)) |
| `sc hub peer` leaf digest (after the first release) | SHA-256 digest; no private key | Until removed | A person, locally | None | No renewal: the peer's own authority renews its leaf, and a person adds the new digest before the old one ends ([sc-integration-hub.md](sc-integration-hub.md)) |
| Trusted key digest (`kd_`) | SHA-256 digest; no private key | Until removed | A person, locally | None | No renewal; replaced locally when the server's key changes, as the owning note says ([logging.md](logging.md), [histories.md](histories.md), [bms-coexistence.md](bms-coexistence.md)) |
| Node signing key pair | Ed25519 and ML-DSA-65 | The node's life | The node | None | Console only: the new pair is announced in a statement signed by both old keys |
| Site recovery key | age hybrid | Until rotated | The node at first setup | None | Console only: a new sheet; older bundles and encrypted archive copies stay on the old key and the posture view lists them |
| Data key | AES-256 | Until rotated | The node | None | `kelva keys rotate`, console (decided) |

**Revocation** (owner question 6). Short lives are the main tool, because rusty-bacnet checks no lists and a site node may be offline from any distribution point. The site authority also writes revocation lists with every signing batch: one from each issuing CA, covering the leaves it signed, and one from the root, covering the issuing CAs. Decommissioning puts the old box's certificates on the next lists. The node keeps the latest list from each site CA it trusts; a list replaces the one held only when its number is higher. Where the node's own verifier is used, it checks the whole chain, and the failure policy is:

| Case | Site authority chains (listener issuing CA, BACnet/SC issuing CA) | Outside authorities (identity provider, webhooks, Haystack, update checks) |
| --- | --- | --- |
| A certificate on a held list | Refused | Refused, where the node holds a list |
| No list held for an issuer in the chain | Allowed, with a posture row, until the first list from that issuer arrives; from then a missing status is refused | Allowed: revocation is not checked, as browsers do for most public chains |
| A held list past its next-update time | Kept in use, never dropped; node alarm "revocation list out of date" at Medium and a posture row until a newer list arrives | Not applicable |

The verifier is configured to match: whole chain, unknown status allowed only where the table says so, list expiry not enforced by the verifier because the alarm covers it. rusty-bacnet settled the same policy on #3167: whole chain and expired lists kept are its defaults, and unknown status is an allow-or-deny choice per configuration, default deny, that applies once any list is configured. The node passes allow for a network until it holds a list from every site CA in that network's chain, then deny; a revoked peer gets its own refusal, and the stack backs off its reconnect. For BACnet/SC this waits on rusty-bacnet accepting lists (see Asks). Until then, and whenever a list refuses a peer, the effect is a link loss for that one network under the supervision note's classes; the core and other networks run on.

**A revoked issuing CA.** The TLS verifier never checks whether a trust anchor is itself revoked; it checks lists only for the certificates below the anchor (rusty-bacnet #3167 is adding documentation and a test for this). The root's list over the issuing CAs therefore works only where the root is the anchor and the peer sends the issuing CA in its chain: the node's own verifier for listener chains. On BACnet/SC the issuing CA is the anchor in the issuer slots, as decided above, so no list can revoke it there, and the node never puts the root in an SC slot to make one work, because that would undo the separation of the two jobs and the standard's default check expects the leaf directly under a slot CA. A compromised BACnet/SC issuing CA is retired by rollover instead: a new issuing CA into the free slot of the node, the hub and every enrolled device, leaves reissued under it, then the old CA removed from its slot. Until it is removed everywhere, the old CA's leaves still verify, so the rollover's checklist lists every device that held it and the posture view shows any that still do.

**Clock.** Every certificate check waits for a trusted clock (AIO-83). A node whose clock is not trusted dials no SC hub and renews nothing; it keeps serving its current listener certificate.

**An expired listener certificate.** A node that was off past its renewal point at a site with no time source would serve an expired certificate, and browsers refuse it outright because HSTS is sent on every response. Two things prevent a lockout. The console shows the listener certificate's end date and offers `kelva certs listener reissue`, where the person at the console types the current date and time and the node issues a fresh node-issued certificate whose validity starts a day before that time and runs 90 days from it. Browsers judge the certificate against their own clocks, so it works however wrong the box's clock is. The node does not set the system clock: the operating system keeps it ([node-lifecycle-security.md](node-lifecycle-security.md), "Time"), and the typed time is used only for this certificate and journaled with who typed it. The clock stays untrusted until the host's time source is fixed. Meanwhile the `kelva` tool on the site network accepts the node authority by fingerprint, so an Administrator can still sign in to read the clock state and health without a browser.

## Signatures that must last

The node signing key becomes a pair, Ed25519 and ML-DSA-65 (owner question 4). Every document in the table below carries both signatures, and `kelva` checks both: a document passes only when both verify. Both public keys are on the recovery sheet and in the node's self-description. The pair still signs nothing the node takes in and never a release.

**What the node signing pair signs** (AIO-839). This table is the one list; every other note points at it.

| Signed | Why | From |
| --- | --- | --- |
| The commissioning handover package | A person hands it to the owner | v0.12 |
| Audit exports and their chain head | Evidence that leaves the box; unsigned and marked so before v0.11.2 | v0.11.2 |
| The decommission record | Proof of what the old box did at its end | v0.12 |
| The support bundle's manifest | A person sends it to someone who must trust its contents | v0.12 |
| The signing batch | The site authority signs only batches that carry both signatures | v0.17 |
| The listener key statement ([site-link.md](site-link.md)) | Lets clients through a relay check the listener key | With the site link |
| The site-link key binding statement | Binds the link key to the node | With the site link |
| The rotation statement | Announces a new pair, signed by both old keys | v0.11.2 |

Not signed: backup bundles (encrypted to the recovery recipient; the manifest carries the chain head and digests), device backup files read from a BACnet device (something the node takes in: kept with a digest and recorded, never signed), and releases. API cursors and session tokens that the node "signs" are keyed integrity checks under their own keys, never signatures of the pair.

A second pair, the **site-link key**, is made for the site link when it arrives (agreed with the site link design, 2026-12-20). It authenticates live connections, so it is kept apart from the signing pair, which binds it with a signed statement. Its private keys are the one exception to the rule that a full bundle carries every key: no bundle holds them, and a restored box pairs again ([site-link.md](site-link.md), “Restoring a box”; design lead, 2026-12-24).

## Backup bundles

Every bundle is encrypted to age's hybrid recipient `age::pq` (ML-KEM-768 with X25519) and to nothing else (owner question 2). The `legacy` feature of the age crate stays off in the node, so a classical recipient cannot be written by mistake. The site recovery key is an age post-quantum identity: a longer string, still printed once on the recovery sheet with a QR code. `kelva recovery rotate` at the console makes a new sheet; the next bundle uses it, and is a whole one ([file-store.md](file-store.md), “Backup and handover”), so that no later bundle builds on one that only the old sheet opens.

## Key storage and the key register

Storage is unchanged: private keys under the data key in `/var/lib/kelva/keys/`, handed to rusty-bacnet as bytes it clears. New is **one key register** in the node store, one row per key (`ky_`) and per certificate (`ce_`), with enrolled peers as `pe_` rows and trusted key digests as `kd_` rows: four new prefixes in the `kelva-base` register. A key pair such as the node signing pair is two key rows, one per algorithm, linked by a shared pair id and rotated together:

| Field | Holds |
| --- | --- |
| Purpose | Listener, a BACnet/SC network `nw_`, node authority, node signing, site link, relay name (the certificate that browsers see through the relay), relay operator (the pinned public keys of the site link's operator, [site-link.md](site-link.md)), data key, site recovery key, log destination (anchors and trusted key digests for log servers), log client (the client key for mutual TLS to them, [logging.md](logging.md)), archive target (anchors and trusted key digests for the S3-compatible store that the site names, [histories.md](histories.md)), Haystack server (anchors and trusted key digests for a Haystack server the driver reads, [bms-coexistence.md](bms-coexistence.md)), `acme account` ([certificate-tooling.md](certificate-tooling.md)), `sc hub peer` (enrolments on a hosted SC network, [sc-integration-hub.md](sc-integration-hub.md)), web push (the node's VAPID key pair, [notifications-escalation.md](notifications-escalation.md)), a trust anchor and what it is trusted for. This list is the one list of purposes: a note that needs a new purpose adds its row here and to the lifecycle table (AIO-837) |
| Algorithm and size | ECDSA P-256, ML-DSA-65, Ed25519 and so on |
| Quantum status | Computed from the policy's algorithm table, never typed |
| Subject, issuer, SHA-256 fingerprint, SPKI digest | As the certificate states, bounded and escaped like rusty-bacnet's diagnosis text |
| Not before, not after, renewal due | UTC instants |
| Where the private key is held | Key file under the data key; none for a trust anchor, a relay operator key, the site recovery key (printed on the sheet only), a `pe_` row or a `kd_` row |
| State | Pending signature, active, superseded, retired, revoked |
| Who and when | Created, activated, retired, with the audit record id |

The certificates page, `kelva certs`, an API read operation and the posture view read it. The running node serves it, with the algorithms its build can use, as a CycloneDX cryptographic bill of materials beside the release's software bill of materials.

TPM-held keys and the post-quantum algorithms of TPM library version 185 wait for hardware that offers them; the edge reference boards have no TPM (AIO-21). The data key's TPM seal is not exposed to a quantum attacker who lacks the chip.

## The kelva tool

**On the node,** through the API, with the same rights and audit as the workspace:

| Command | Does | Where |
| --- | --- | --- |
| `kelva certs list`, `show <id>` | The key register | Anywhere |
| `kelva certs request <purpose>` | A new key and signing request for the listener or an SC network, or takes in a field device's request for a device already bound to one of the node's SC networks, whose Device UUID matches the request, or the BMS's request for a Device UUID that has a `pe_` row with no digest on a hosted SC network, so it travels in the next signing batch | Remote with a fresh second factor |
| `kelva certs batch export`, `import <file>` | Every pending request in one signing batch, signed with both node signing keys; the reply installs each certificate and revocation list after checking it against its key, names and purpose. Every issuer in a reply must chain to an anchor already trusted for that purpose; a reply that brings a new issuer, a rollover CA included, is held until a person adds that issuer locally, because adding trust is local only | Remote with a fresh second factor |
| `kelva certs install <file>` | One certificate or chain from an outside authority, under the same rule: it must chain to an anchor already trusted for its purpose | Remote with a fresh second factor |
| `kelva certs trust add`, `remove` | A trust anchor for a purpose | Remove remote; add local only: the add is marked as widening remote reach, so a remote add is refused with `setting_remote_cannot_widen` ([settings-and-rights.md](settings-and-rights.md), case 66) |
| `kelva crypto report` | Register, negotiated sessions by kind, quantum status per surface, the bill of materials | Anywhere |
| `kelva node-authority rotate`, `kelva signing-key rotate`, `kelva recovery rotate`, `kelva keys rotate` | The four rotations | Console only |
| `kelva certs listener reissue` | A fresh node-issued listener certificate dated from a time the person types at the console (the system clock is not set), for a node whose certificate ended while its clock was untrusted | Console only |

**The offline authority,** `kelva authority`, is built with the `kelva` tool and shipped both in the node package and as its own archive for a laptop. It refuses to run on a box that holds a node store:

| Command | Does |
| --- | --- |
| `init` | Root and the two issuing CAs, fingerprints printed; the authority directory encrypted with a passphrase (age's scrypt recipient) and a second copy to the site recovery key |
| `enrol <self-description>` | Records a node's id, names, addresses, BACnet/SC networks and two public signing keys. Before it records them, the person compares the signing key fingerprints with those the node's console prints and the recovery sheet carries. The authority then signs only batches that node signed with both keys: listener certificates only for names and addresses the node owns, a log client certificate only for the node itself, and SC certificates only for the node itself or for Device UUIDs the batch lists under one of the node's enrolled networks, each shown to the person for approval |
| `sign <batch>` | Shows each request (subject, names, algorithm, fingerprint, purpose), asks the person to approve each, issues, and writes the reply with issuer certificates and fresh revocation lists |
| `cari import`, `export` | The standard's CA interchange archive, for field devices and BMS tools |
| `revoke <fingerprint>` | Adds to the next revocation list |
| `rollover <issuing CA>` | The successor CA and the two-slot BACnet/SC rollover or the listener reissue |
| `ml-dsa init` | The opt-in all-ML-DSA hierarchy (ML-DSA-87 root, ML-DSA-65 issuing CA and leaves) for an SC network whose devices all run rusty-bacnet's `ml-dsa-required` |

The authority writes no cryptography of its own; it signs with rcgen. A hardware token for the root is left for later; common tokens hold P-384 but not ML-DSA. Pushing certificates to field devices over BACnet waits until after the first release and rusty-bacnet #2862 (owner question 7).

**Bounds on what the node and the authority read.** Every certificate, chain, signing request, batch, reply, revocation list and CA interchange archive is hostile input: refused with a typed error, within a memory and time bound, never a panic (suite S2). First figures: a certificate or request at most 16 KiB; a chain at most 4 certificates deep and 64 KiB; a batch or reply at most 256 entries and 2 MiB; a revocation list at most 100,000 entries and 4 MiB. A CA interchange archive is unpacked like a release archive ([node-updater.md](node-updater.md)): only regular files, no links, devices or `..`, at most 64 files and 4 MiB in all, into a fresh directory.

## Post-quantum authentication

ECDSA stays the default (owner question 5). The opt-in all-ML-DSA BACnet/SC hierarchy ships at v0.17 for sites where every SC device runs rusty-bacnet. The listener serves an ML-DSA certificate beside the classical one, chosen by the signature schemes the client offers, once the major phone browsers verify ML-DSA under a privately installed root. The decision is revisited after addendum 135-2024de is published and at each release. rusty-bacnet is adopting the draft's second BACnet/SC profile (ML-DSA-44 signatures, ML-KEM-768 key exchange without an elliptic-curve half) now, as a draft to adjust on publication (#3172): `prefer-hybrid` also offers pure ML-KEM-768 after the hybrids and before the classical groups, a new `post-quantum-required` policy admits a hybrid or pure ML-KEM-768 and refuses classical groups (`hybrid-required` stays the stricter one), `ml-dsa-required` admits ML-DSA-44 beside 65 and 87, and session reports name the profile a session matched. Once the pin has #3172, the opt-in hierarchy may issue ML-DSA-44 leaves beside ML-DSA-65 where a network runs the new profile; before it, ML-DSA-44 leaves verify under the default policy but not under `ml-dsa-required`. The floor below allows that pairing only on a BACnet/SC network set to the standard's post-quantum profile, never on the listener or an outbound client.

**Automated enrolment (addendum 135-2024dd).** The node stays a client and never a signer. Its hand-carried path, the signing batch and CA interchange archives, comes at v0.17 Integrate and stays as decided (owner question 7). The network path that comes later fits that annex: the node, or `kelva authority` on its laptop acting as the server, would exchange the same archives over HTTPS. A site whose BMS already runs such a server would have the node submit to it with an installer's API key, held as a secret. Revisit when the annex is published. rusty-bacnet read the draft (#3168): it is an HTTPS exchange of CA interchange archives with an API key issued beforehand, with no ACME accounts, challenges or revocation and nothing new on the device; revocation lists are not carried, so they stay a local matter. The authority's role would be the server in its front-for-the-CA form, queueing requests and serving results once a batch is signed offline. A client in the stack is #3171, waiting on publication.

## The workspace

One page under node administration, **Certificates and keys**, for Administrators, read only for anyone with Read audit:

- One row per register entry: purpose, subject, issuer, algorithm, a quantum status chip, days left (amber at 30, red at 7), state; filters by purpose and "needs action".
- A banner counts certificates waiting for a signature, ending within 30 days, or superseded but still trusted, each with one action.
- A three-step signing batch sheet: review, download (signed by the node), upload the reply. The upload shows what each certificate replaces and the listener's confirm window, then asks for the fresh second factor.
- The listener card shows the share of hybrid sessions over 7 days; each BACnet/SC network page shows its hub session report.
- During a node authority rotation, the setup page shows both QR codes.
- Posture view rows (AIO-278): TLS 1.2 allowed; any `classical-only` surface; any certificate under 30 days; bundles on an old recovery key; a trust anchor added in the last 7 days; a high share of classical listener sessions.
- The node alarm "certificate near expiry" is Low at 30 days and Medium at 7; an ended SC certificate is High and names the network that dropped.

## Rights, settings and origin

**Manage certificates** joins the rights register beside Manage secrets: held by Administrator, never granted by name, never held by an agent (owner question 8). What it covers is defined once, in the rights register of [settings-and-rights.md](settings-and-rights.md) (AIO-841). Agents may read and explain the register and draft nothing here. The Administrator starter role in [configuration-identity.md](configuration-identity.md) gains it.

**Settings group "Certificates and cryptography"** is a safety group in [settings-and-rights.md](settings-and-rights.md): every change, either way, needs Change settings, Administer access, a fresh sign-in and a reason, and each choice declares its order.

| Setting | Default | Safer direction |
| --- | --- | --- |
| Key exchange policy per surface (listener, each SC network, outbound clients) | `prefer-hybrid` | `hybrid-required` |
| TLS 1.2 allowed on the listener | Off | Off |
| BACnet/SC hub name check | On | On |
| BACnet/SC hub key pins | None | More pins |
| BACnet/SC authentication policy | `any-supported` | `ml-dsa-required` |
| Renewal lead time | Half its life (node-issued); 45 days before it ends (authority-issued) | Earlier |
| Expiry alarm thresholds | 30 and 7 days | Earlier |
| Longest certificate life accepted from an outside authority | 398 days | Shorter |

**Fixed floors** (`setting_fixed_floor`): no plain HTTP on any listener or client of the node, with one named exception, which is the assistant process's and not the node's: a model endpoint at a site-network address, while the AI and agents setting allows it ([assistant-process.md](assistant-process.md); AIO-918); nothing below TLS 1.2; TLS 1.2 only with AEAD suites; a bundle only to a hybrid recipient; no ML-KEM without an elliptic-curve half, except on a BACnet/SC network set to the standard's post-quantum profile once that is published; no hub name check off without at least one key pin; no `ml-dsa-required` on an SC network unless it is also `hybrid-required` and no classical CA sits in its issuer slots (rusty-bacnet refuses that pairing, so the setting refuses it first).

**No weaker retry.** A connection that fails under the policy in force is never tried again with weaker cryptography, on any surface.

**Changes that could drop a link.** A change to the listener's key exchange policy or its TLS 1.2 setting is a reachability change and reverts unless confirmed inside the window. Until the window is there (v0.7, AIO-470), both are shown and cannot be changed. Moving an SC network to `hybrid-required` is refused with `setting_precondition_unmet` while the hub's latest session report shows a classical key exchange.

**Origin** (agreed with [remote-administration.md](remote-administration.md)):

| Act | Remote | Site network | Console |
| --- | --- | --- | --- |
| Read the register, the report, session reports | Yes | Yes | Yes |
| Signing request, signing batch, install a certificate, renew | Yes, with a fresh second factor | Yes | Yes |
| Remove a trust anchor | Yes, with a fresh second factor | Yes | Yes |
| Install a reply or chain that brings a new issuer, a rollover CA included | No: it adds trust; held until added locally | Yes, with a reason | Yes |
| Add a trust anchor | No: a looser change, refused remotely | Yes, with a reason | Yes |
| Change a setting in this group | Tightening only | Yes | Yes |
| Rotate the data key, the recovery key, the node authority, the node signing key | No | No | Yes |

A new listener certificate is a reachability change: it reverts unless confirmed inside the window, so a remote session that installs a bad one gets the old one back instead of being locked out.

## Asks of other repositories

Of rusty-bacnet, in one public-safe note:

1. Accept revocation lists (from the issuing CA and from the root) in the node and hub TLS configurations, through rustls-webpki's own CRL support, with the host choosing whole-chain checking, whether an unknown status is allowed, and that an expired list stays in use; a typed refusal for a revoked peer. Filed as rusty-bacnet #3167; the host's three policies are the table under Revocation.
2. Keep #3148 (the connection doctor in `bacnet-ops`) on its list; no reorder asked. Kept, with the revocation verdict added.
3. With #2862, a small public reader and writer for the CA interchange archive, so `kelva authority` and the stack share one. Filed as #3170 (split out of #2862): public and fuzzed, bounded input, typed errors, and private keys left out by default.
4. Read addendum 135-2024de's public review draft and say what it changes in the required profile, the PICS and the certificate rows. Answered on #3168 (closed): the draft adds a second required profile, adopted as #3172; session reports naming pure ML-KEM-768 are #3169. Addendum 135-2024dd was read in the same pass.

Nothing is asked of the engine, library or ontology.

## Owner decisions

| # | Question | Answer |
| --- | --- | --- |
| 1 | Should the HTTPS listener be TLS 1.3 only by default, with hybrid key exchange first? | Decided 2026-12-20: yes, TLS 1.2 an off setting, as recommended |
| 2 | Should backup bundles be encrypted only to age's hybrid recipient? | Decided 2026-12-20: yes, as recommended |
| 3 | How do BACnet/SC certificates relate to the node's other certificates? | Decided 2026-12-20: same site root, its own BACnet/SC issuing CA, never the same certificate, signed offline, as recommended |
| 4 | Should long-lived documents carry an ML-DSA signature beside Ed25519? | Decided 2026-12-20: both, both checked, as recommended |
| 5 | When do certificates move to ML-DSA? | Decided 2026-12-20: prepared now, default later, as recommended |
| 6 | How are certificates revoked? | Decided 2026-12-20: short lives plus revocation lists, as recommended |
| 7 | Does Kelva's authority enrol other BACnet/SC devices? | Decided 2026-12-20: by batch at v0.12, over the network after the first release, as recommended. The batch moved to v0.17 (owner, 2026-12-22) |
| 8 | Who manages certificates, and from where? | Decided 2026-12-20: Manage certificates right and the origin rules above, as recommended |

## Options rejected

| Option | Why not |
| --- | --- |
| One certificate for the listener and BACnet/SC | A leak of either exposes both, and SC devices would trust the listener's CA |
| The node signing certificates for other devices | Reverses AIO-177: the box attackers target first would hold a key that signs for others |
| Keeping TLS 1.2 on by default | Its sessions get only classical key exchange |
| A classical or dual recipient on bundles | The classical recipient stays the weak point for the site's life |
| ML-DSA by default on BACnet/SC | Devices with only the standard's required profile could not join |
| Composite certificates | Still drafts; pure ML-DSA certificates are a published standard |
| Revocation lists alone with long lives | The stacks check no lists today |

## Follow-up work

| Milestone | Issue | Change |
| --- | --- | --- |
| v0.2 Core | AIO-549 settings register | The certificates and cryptography group as a safety group. Its settings, its floors and the presets come with their own issues |
| v0.4 Serve | New: one crypto policy for every TLS surface | Lists per policy, TLS 1.3 only by default, session counts, the algorithm table; blocks AIO-264 |
| v0.4 Serve | AIO-264 HTTPS listener | Uses the policy; its certificate is in the key register |
| v0.4 Serve | New: the key register | `ky_` and `ce_`, read operation, `kelva certs list` and `show` |
| v0.4 Serve | AIO-1027 data key | In a root-only key file, with the secrets table; the listener’s private key is the first under it; AIO-265 seals it to the TPM and rotates it at v0.11.2 Harden |
| v0.4 Serve | AIO-551 rights register | Manage certificates |
| v0.5.2 Install | AIO-1159 the first full bundle and the recovery key | `age::pq` only, `legacy` off, from the first bundle on |
| v0.12 First release | AIO-115 the rest of the bundle | Recovery key rotation |
| v0.11.2 Harden | AIO-471 node authority | Console rotation, 90-day listener certificates |
| v0.11.2 Harden | AIO-472 node signing key | The Ed25519 and ML-DSA-65 pair and its rotation statement |
| v0.11.2 Harden | AIO-267 site CA certificates | One signing request for the listener, the upload checked against its key, names and chain, the ceiling on a certificate's life when an outside CA issues it, expiry alarms |
| v0.17 Integrate | New: the signing batch on the node (AIO-1025) | Batch export and import with every pending request, the reply's revocation lists and what a missing or old one means, the ceiling of AIO-267 on every certificate in a reply; built with the authority that signs the batch |
| v0.17 Integrate | New: the offline authority | `kelva authority`, split out of AIO-277 |
| v0.17 Integrate | AIO-277 BACnet/SC node | Settings per network, session report as a device fact |
| v0.17 Integrate | New: the certificates and keys page | Page, signing batch sheet, alarms, the bill of materials, with AIO-278's posture rows |
| After the first release | Not cut | Certificates pushed to field devices over BACnet, an ML-DSA listener certificate, ACME with a DNS challenge (ACME on the site network is v0.17, [certificate-tooling.md](certificate-tooling.md)), a TPM-held listener key |

## Sources

- kelva `development` at 5a005d0, brought up to date on 2026-12-20 with the settings, updater and supervision notes; the remote administration note.
- rusty-bacnet `dev` at f7b6df9: `README.md`, `docs/sc-post-quantum.md`, `docs/design/sc-network-port.md` sections 6.6 to 6.8 and 7.4, `docs/sc-check.md`, issues #2862 and #3148.
- The age crate changelog for 0.13.0; crates.io versions on 2026-12-20 (rustls 0.23.49, aws-lc-rs 1.20.0, rcgen 0.14.12, age 0.13.0).
- NIST IR 8547, final version of 2026-10-27; ASHRAE Standards Actions of 2026-12-11; the public review drafts of addenda 135-2024de (first advisory) and 135-2024dd (first publication), read 2026-12-20 and not reproduced; rusty-bacnet #3167 as settled on 2026-12-20; RFC 9881; RFC 10024; the TPM 2.0 library specification, version 185.
- Browser support from vendor release notes and public support tables, read 2026-12-20.

Checked by the build lead's review: ML-DSA signing in aws-lc-rs 1.20.0 is stable; rcgen 0.14.12 loads ML-DSA keys; rustls-webpki 0.103.17's CRL defaults. Not checked: the published text of Annex AB and addendum cs, and the final text of either draft addendum; that BMS hubs handle the larger hybrid first message (rusty-bacnet has tested rustls peers only); whether phones accept an ML-DSA authority installed by hand. No crate here was built or tried.
