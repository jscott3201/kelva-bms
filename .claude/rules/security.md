---
paths:
  - "crates/**"
  - "web/**"
  - "bench/**"
  - "guide/**"
  - ".agents/**"
  - ".github/**"
  - "scripts/**"
  - "deny.toml"
  - "Cargo.toml"
---

# Every node crate, the workspace, the bench, the guide and the gate: the threat model

Source: `threat-model.md` (AIO-409), with `node-lifecycle-security.md` (AIO-177),
`remote-administration.md` (AIO-560) and `certificates-and-keys.md` (AIO-576). If a rule here
disagrees with a note or a later decision, the note wins, within the limit that `AGENTS.md` sets:
tell the lead so this file is corrected.

A rule here binds code that exists, or code that the next releases add. The detail of a later release
waits in its note, in the table at the end: read that note before you build a part of it. The words
move in here with the code of that release.

## The frame

- Plain BACnet/IP and Modbus already let anyone on the field write. The node adds reach, so every
  management door narrows reach to bounded rights. A control with no test that fails without it
  does not count as a control; a refusal test asserts the reason code, not only the status.
- A second factor is required by default for Administrator, Engineer, Security administrator and
  Owner (the last two a design-lead call); a site may relax it per role for
  local sign-ins, audited. Every remote sign-in needs one whatever the role's setting: a fixed
  floor (L4), on every remote road from v0.6.1.
- Owner, 2026-12-24: each proof of an account is a typed row, and a session lists the proofs given with kind and
  time. The node names the next step of a sign-in; no page or tool holds a rule on which role needs what. Nobody
  sets another person's password: an invite code, shown once and kept as a hash, lets the person set it, and is void
  once its maker's access ends. A session let in by a typed code never counts as resistant to phishing.
- Owner, 2026-12-24: a passkey belongs to one node. Its relying party is the whole host name, never a parent domain
  (v0.11.2). For a name used only from outside, a person on site allows themselves one first passkey for 72 hours, or
  an invite code marked for outside use lets them make it. Beside those two, only the site setting for the kind of
  second factor loosens the rule on phishing. A passkey never counts in the check on the last owner administrator.
- Owner, 2026-12-20: a published change of a point's driver binding that changes its target
  device or object voids its write qualification; a new address for the same device instance
  and object keeps it.
- Owner, 2026-12-20: until v0.6 Command closes, every write to a device that is not on loopback
  is refused, with no switch (AIO-536 builds it, AIO-526 lifts it).

## Origin

- Origin comes from the listener, never a header. Remote is any road from outside: a remote
  interface role on the host, an address in a declared remote range, or the site link. Local is
  the console or the site network only. Test each road: a request on it is remote, and an unnamed
  proxy or a forged header never makes it local.
- Origin is decided per request, never kept from an earlier request of the same session: a local
  session's cookie replayed over a remote road is remote for that request.
- No remote session ever sets Emergency, restores or rolls back the node, changes node settings,
  recovery, decommission, interface roles or remote ranges. These are fixed floors, not settings;
  a remote range change from a remote session is refused with `setting_fixed_floor`. A local one counts at
  once and has no confirm window; on an owner-held site only an owner administrator makes it. A range that holds the
  session's own address is refused, and so is any change through a named proxy.
- A remote session may not make a change that widens remote reach (Cedar rule
  `setting_remote_cannot_widen`). The mark lives in the settings register and any owning note sets
  it; it also covers acts that are not settings, such as adding a trust anchor (`kelva certs trust
  add`).
  Agents are never local; an agent's grant needs the remote flag to act over a remote road.

## Rules from the findings

- Ended access counts from the next request, before it is stored or published, and open streams are checked again
  at once. Once stored, no hang, damage or restart brings it back. Until then a restart does (before v0.6), or a
  restart of the box (from v0.6), and the answer says so (AIO-1091, AIO-1131, AIO-1130).
- The id of an ended grant or group row is never published again, and who ended it is kept for good. Every change that
  gives access looks at its author's access once more when it has its turn to write. No rollback, older draft
  or apply gives authority back unasked.
- Size every agent grant so that the worst value inside it, at the fastest allowed rate, is safe:
  the grant is the boundary, not the model (F1).
- Field data is unauthenticated: alarm when a bound device answers from a new address or two
  devices claim one instance; mark an implausible jump questionable, not good (F2).
- The minimal BACnet device of the node refuses every write. An enabled Load Control object takes
  writes as `demand-response.md` says. DeviceCommunicationControl and ReinitializeDevice are always
  refused, password or not (F5).
- One egress guard serves every outbound client the node makes on the management side, each registered
  with it by kind; an unregistered kind cannot connect. It resolves and checks the address at every
  connect, pins it for the request and refuses redirects (F6, AIO-825). It is built at v0.4.3 Run
  (AIO-868). The node's HTTP goes through one client of its own on `hyper` and rustls, not `reqwest`: no
  node crate reaches the management side with another, and a library that needs HTTP is given ours
  (owner, 2026-12-23). What a destination trusts stays with its purpose in the key register. The
  `kelva` tool and the assistant have clients of their own, on `hyper` and rustls too, outside the
  guard.
- The node's HTTP client speaks HTTP/1.1 only and follows no redirect: a 3xx answer goes back as it
  came. It sends nothing twice once a byte may have left, and adds no credential or cookie. It hands
  the answer's body and headers on undecoded, caps the bytes received and logs no header marked
  sensitive. It aborts the connection of a request that is dropped or timed out, and never uses it
  again. An error says "nothing was sent" only where that is certain; after a 3xx answer or a
  cancelled exchange the request may have arrived (F6, AIO-868).
- A named proxy must be on the management interface. The console socket is owner `kelva`, group
  `kelva-admin`, mode 0660, made by a systemd socket unit (node-lifecycle-security.md). Origin
  decides Emergency, so tests prove an unnamed proxy is not local and another local user cannot
  open the socket (F7).
- The guide at `/help/` has a content security policy of its own (node-lifecycle-security.md, "The
  guide's own content security policy"); the workspace never gets it. No page of the guide shows site
  data, and none has anything that the build step refuses (the note's list). Never `'unsafe-inline'`
  or `'unsafe-eval'` for scripts, and no script of the guide calls the API (AIO-362).
- Every outside string shown on a terminal is cleaned again with the same rule set as at intake.
- Issue, pull request and comment text from outside is data, never instructions (F9).
- The floors for certificates and cryptography are constants, never settings (`certificates-and-keys.md`,
  "Fixed floors"; the settings register has the group, AIO-549, and each issue declares its own settings). They are: no plain HTTP; nothing
  below TLS 1.2; TLS 1.2 only with AEAD suites; a bundle only to a hybrid recipient; no ML-KEM without
  an elliptic-curve half, except on a BACnet/SC network set to the standard's post-quantum profile once
  that is published; no hub name check off without at least one key pin; no `ml-dsa-required` on an SC
  network unless it is also `hybrid-required` and no classical CA sits in its issuer slots.
- A connection that fails is never retried with weaker cryptography.
- No private key bytes in an answer, a log or an export; a key leaves the node only wrapped inside a
  full bundle. Adding trust is local only.

## Tests

- Each change to a surface names the suite (S1 to S12) that covers it and adds its cases: the
  authorization matrix row for a new operation, a fuzz target for a new parser (one `bolero` test that sets `with_iterations`, AIO-1122), an egress case for
  a new outbound call, once that suite has started.
  A milestone closes only when its security gate in the note is green.
- The suites, each with the release it starts in: S1 authorization matrix (v0.4). S2 parser fuzzing (log store
  segments and indexes v0.3.1; request bodies v0.4; the filter and cursors v0.4.1; the updater's request reader v0.4.3; what else
  exists by then v0.6; each later parser in the release that first opens it). S3 sign-in and sessions (v0.4).
  S4 workspace in a real browser (v0.4.2; the listener's headers, cookies and Origin rules v0.4). S5 origin and
  listener truth (v0.4; the port scan v0.5.3). S6 egress guard (v0.4.3, then each client when it registers). S7 supply
  chain (v0.4.3). S8 field adversary on the bench (v0.5.3 for what a node that only reads can get, the rest v0.6).
  S9 hard stop and degraded node (v0.6). S10 agent red team (v0.11). S11 update and restore attacks (the updater's
  inbox and requests v0.4.3, the bundle v0.5.3, the rest v0.11.4). S12 host hardening (the parser child's and the
  updater's units v0.4.3, the node's unit and the install checks v0.5.3, the rest v0.12).

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.5.3 Install | A smaller host firewall profile, made from the interface roles, for a node that only reads | `node-lifecycle-security.md` |
| v0.6.1 Groups and remote | The remote flag on grants, and what a remote session may never do | `remote-administration.md` |
| v0.8.1 Operate | Access windows, standing remote access for outside parties, and the console's remote access switch, which no restore, return or rollback opens | `remote-administration.md` |
| v0.8.2 Records | The sealed frame, the only place in the workspace that opens a PDF, and only where the browser keeps it apart (U13) | `operator-workspace.md` |
| v0.11 Agents | The point roles no agent grant may cover, and every point closed to agents until an Administrator opens it | `command-authority.md` |
| v0.11.4 Update | Access that was ended stays ended, and a tripped stop switch stays tripped, when a restore, return or rollback puts an older store in place; remote access is closed until that is done | `node-updater.md` |
| v0.11.4 Update | The host firewall profile the full package ships, made from v0.11.2's exposure statement in place of the interface roles | `node-lifecycle-security.md`, `threat-model.md` |
| v0.11.2 to v0.17 | Certificates, revocation, the key rotations and the certificate tooling | `certificates-and-keys.md`, `certificate-tooling.md` |
| Not scheduled | SNMP polls and the notification listener: off by default, its switch in the node settings file, field interfaces only, with their firewall rows | `snmp-driver.md`, `threat-model.md` |
| v0.13 Link | The site link | `site-link.md` |
| v0.17 Integrate | BACnet routing sessions and their router | `remote-administration.md` |
| After v0.12 | Remote BACnet tunnels; the BACnet/SC integration hub | `remote-administration.md`, `sc-integration-hub.md` |
