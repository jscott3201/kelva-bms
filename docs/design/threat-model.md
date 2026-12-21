# Kelva threat model and security test plan (AIO-409)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-409). This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

**Since acceptance.** The owner accepted the note on 2026-12-19, and with it each finding's fix became a decision; question 2 stays deferred. The build lead's review of 20 December corrected it against the built code and the later notes: the v0.1 gate row, the console socket (already settled in the lifecycle note), what v0.1 already builds, the release gates and suites mapped to the milestones as renamed on 20 December, and the owner's decision of 20 December on binding changes, which this change also writes into [command-authority.md](command-authority.md). Passages in other notes still to amend, each by its own pull request: [configuration-identity.md](configuration-identity.md), where the second factor “can be required by role” becomes the default for Administrator, Engineer and remote sign-ins (question 1); [node-lifecycle-security.md](node-lifecycle-security.md), for the firewall profile and SSH on management only (question 3) and the chain head leaving the box only once a person sets up a sender (F10); [api-agent-interface.md](api-agent-interface.md), its Never row and rights register (agents never hold device-action rights, W9, and the deny list of question 4); command-authority.md, the question 4 deny list; [simulation-bench.md](simulation-bench.md), the attacker host for S8 and the hard-stop harness for S9.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** Requirements L3 to L5 apply to every remote road, not only the site link: a VPN interface on the host and addresses in declared remote ranges also carry origin remote. An undeclared VPN onto the management network still looks local, and the posture view warns until ranges are declared. BACnet routing sessions and, after the first release, the remote BACnet tunnel are new reach into the field: read-only, off by default, time-boxed and audited; no write passes them, and no TCP relay to a device exists in v1. Suites S1 and S5 run with each road.

**Amended after the priority array cross-note pass (design lead, 2026-12-21; AIO-816, AIO-818, AIO-823).** New row B21: a followed relinquish default passes the point’s limits before it is followed. F2’s orphan alarm leaves out a slot a field schedule holds. W6 covers virtual-array points too.

**Amended 2026-12-20** by [certificates-and-keys.md](certificates-and-keys.md) (AIO-576): row B11 now names the 90-day SC certificates and the authority's revocation lists, and rows H11 to H14 add the post-quantum and site authority threats.

**Amended 2026-12-20** by [certificate-tooling.md](certificate-tooling.md) (AIO-785): rows B11, H4 and H14 are extended for hand-renewed sites, the trust kit and many sites on one laptop, and rows H15 to H17 add the site-network ACME challenge, a hostile ACME server and the laptop tool that updates itself.

**Amended by [site-link.md](site-link.md) (AIO-51, owner, 2026-12-20).** Section 6 is designed there: an outer tunnel from the node to a paired relay, carrying one stream per client connection that the node terminates. L6 is met by a separate site-link key made at pairing on site, the relay's key pinned at pairing, and signed challenges in both directions with Ed25519 and ML-DSA-65. A TLS-inspecting proxy may be trusted for the outer tunnel only; inner sessions stay end to end. L2 reads, as decided by the owner on 2026-12-20: a relay compromise yields no sessions for clients that pin the node's key (the `kelva` tool, agent hosts, the project's services), and is detected through Certificate Transparency for browsers on a name in the relay's domain; a site may give the node a name under a domain it controls for browser use.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** G3 and F8 narrow: every agent credential the assistant holds (its own renewal secret, each role's, the access tokens they are exchanged for and every Front desk token) is bound to the `local-agent` road and refused on the HTTPS listener and the site link, so a credential taken from the assistant works only on the agent socket from the `kelva-assistant` user; they are systemd encrypted credentials sealed to the TPM where the box has one. The assistant unit joins S12's `systemd-analyze security` list, and the host firewall profile (F3) gains a rule dropping inbound traffic to its cgroup.

## Summary

The accepted notes already hold most of the controls a site node needs. What was missing is the attacker’s view across all of them, and a test plan that proves each control before the milestone that depends on it. This document supplies both. The owner accepted it on 2026-12-19. It is design only: nothing here is built or measured.

**The one idea that frames everything.** On a plain BACnet/IP or Modbus network, anyone who can send a packet can already write any point at any priority. A Kelva node adds no new power on the field side. What it adds is *reach*: it makes the field reachable from the management network, the API, agents, and later the site link. So the node’s security job is to make sure that every door on the management side narrows who can reach the field to the bounded rights the notes define. It must never widen it.

**Top risks, in order of consequence:**

1. **A level 3 agent steered by text it read.** Device names, alarm text and proposer notes reach the model. The existing rule that a reading call cannot also write does not stop a model whose context is already tainted. The real boundary is the grant’s bounds, budgets and leases, so they must be sized as if an attacker picks every value inside them (finding F1, owner question 4).
2. **Spoofed field data.** BACnet/IP has no authentication. Forged samples can mislead sequences, and a forged read back can defeat the “release only if ours” check (F2).
3. **The node as a pivot between management and field.** A dual-homed box that is compromised bridges two networks that a site kept apart (F3, owner question 3).
4. **Account takeover on the management side.** This becomes real the moment v0.4 Serve opens the API. A second factor was offered but not required by default; the owner made it the default for Administrator, Engineer and remote sign-ins (F4, question 1).
5. **Tampered builds or content.** Sigstore signing covers releases. The pipeline that produces them, including the coding agents that write the code, needs the same care once the repository goes public (F9).

**What must land before v0.4 Serve opens the API:** sign-in with lockout and a second factor for administrators; the TLS listener with origin taken from the interface; the content security policy and cookie rules; an authorization matrix test generated from the operation catalog; the egress guard with its S6 cases (AIO-868); and this threat model reviewed. Fuzz targets on every parser the node owns, and a minimal BACnet device that refuses writes, DeviceCommunicationControl and ReinitializeDevice, land by v0.6 Command, before the node writes to equipment. The full gate list by milestone is in *Release gates*.

The owner answered the four owner questions on 2026-12-19. A second factor is required by default for Administrator, Engineer and remote sign-ins. The host firewall profile is on by default. A shipped list of point roles is off limits to every agent grant. The outside penetration test is deferred until the pilot site is chosen.

## Scope, assets and security goals

The scope is one Kelva site node and everything that talks to it: people, services, agents, field devices, the update and content supply chain, and the site link when it arrives. Fire, life safety and access control are out of scope, as the product already decided. Field controllers keep their own hard-wired safeties (freezestats, high static limits). The node is supervisory, and this document assumes those safeties exist and does not rely on the node for them.

### Assets, ranked by what their loss costs

| Asset | Why it matters | Worst plausible loss |
| --- | --- | --- |
| Equipment behaviour | The node writes setpoints, modes and some direct outputs | Frozen coils, over-pressured ducts, lost ventilation, lost cooling in a server room, pressure loss in a lab or clinic |
| The operator’s view | People act on what the workspace shows | A blinded or lied-to operator misses a real alarm or acts on a fake one |
| Authority records | The ledger, grants, level table, allow list and stop switches decide who may write | An attacker who raises a level, adds a grant or resets a stop switch gets durable control |
| Credentials and keys | Sessions, tokens, the data key, listener and BACnet/SC keys, the node CA and signing key, OIDC and OpenADR secrets | Impersonation of people, the node or the site |
| The audit trail | Answers who did what to the equipment | An attacker erases their tracks, or a site cannot prove what happened |
| Site configuration and bindings | A binding decides which physical object a point id reaches | A published binding change moves a qualified, allowed point to another object, so a write lands on equipment nobody tested (W10) |
| Site data | Floor plans, the point list, history, occupancy counts, occupant request references | Reconnaissance for a physical or cyber attack; personal data exposure |
| Availability of the node | Schedules, sequences, alarms and demand response depend on it | Loss of supervision. Field controllers keep running on their own logic |
| Backups and the recovery key | One bundle holds the whole site, secrets included | A stolen bundle plus a stolen recovery sheet is the whole site |
| The build and content supply chain | Releases, engine and library pins, npm and crates dependencies, imported content | Every node that updates runs the attacker’s code |

### Security goals

1. **No write a grant does not allow.** Every change to equipment passes command authority with a principal, a right, a level, bounds and a record. This holds for every door: API, workspace, MCP, served BACnet objects and the site link.
2. **Fail toward letting go.** When the node is attacked, overloaded or confused, automation and agent claims release to the field controller’s own logic, as the accepted fail-safe already says.
3. **The node never widens reach.** It neither routes nor bridges between management and field, and it opens no listener the lifecycle note did not allow.
4. **The operator can always tell truth from guess.** Stale, spoofed or unconfirmed values are marked as such. They never look live.
5. **Every act is attributable and tamper-evident,** and the evidence survives the node.
6. **Nothing leaves the site unless a person set it up.**
7. **AI off is as safe as AI on.** Agents gain no path a person lacks, and removing them removes their surface entirely.

The design target stays IEC 62443-4-2 security level 2 (AIO-177), with no claim made. This document is the threat model that a 62443-4-1 style process expects, and AIO-278 will review against it.

## System view: trust zones and boundaries

Four zones meet at the node, and every path to equipment runs through one function and one service inside it.

*Diagram (not exported): every path to equipment crosses command authority (trust zones of one site node · 4 zones, 1 write path)*

The four boundaries the threat tables refer to:

| Boundary | Crossed by | What guards it |
| --- | --- | --- |
| Outside to node | Nothing inbound in v1; outbound calls to configured destinations; the site link later | No inbound path, egress guard, update signature, end-to-end TLS through the relay later |
| Management network to node | People, services, agents over HTTPS; SSH to the host | TLS, sign-in, the decision function, origin from the interface |
| The box itself | The console socket, root, the disk | Socket permissions, data key sealed to the TPM, recovery only with operating-system rights |
| Node to field | Driver reads and writes, the node’s own BACnet device, served objects | Command authority for every write; intake marks quality; no routing between sides |

The node’s own internal line, between services and the drivers’ write half, is the one that matters most: no service, agent tool or diagnostic can reach a device write except through command authority, and the driver contract has no other call for it (AIO-8, AIO-15).

## Adversaries and assumptions

| Adversary | Where they start | What they can do with no help from Kelva | Main goal |
| --- | --- | --- | --- |
| A1. Someone on the field network | A laptop, a compromised controller or an IoT device on the BACnet, Modbus or SNMP segment | Read and write any device, spoof any device, flood broadcasts | Tamper with equipment, or blind the node |
| A2. Someone on the management network | A compromised workstation, a guest on a flat building network | Reach the HTTPS listener and SSH | Take over an account, then command through the node |
| A3. A malicious or careless insider | A valid account: operator, integrator, departed contractor | Everything their grants allow | Write beyond their role, erase traces, keep access after leaving |
| A4. A text injector | Can set a BACnet object name, an alarm message, a Haystack tag, a proposal note or an occupant reference | Put words in front of an agent or a person | Steer a level 3 agent, or fool an operator |
| A5. A remote attacker | The internet | Nothing in v1: there is no inbound path. With the site link, they reach the relay and the remote sign-in | Remote takeover at scale |
| A6. A supply chain attacker | A dependency, an action, a compromised GitHub account, an AI coding agent fed hostile text | Changes the code every node runs | Persistent, fleet-wide access |
| A7. Someone with the box | Physical access, a stolen disk, a stolen backup bundle, root on the host | Read disks, reboot, attach a console | Secrets, the site’s data, a foothold |
| A8. A spoofed outside service | A fake identity provider, OpenADR server, Haystack server, time source or webhook receiver | Feed false events, prices, time or tokens | Trigger demand shedding, shift schedules, mint sessions |

### Assumptions

- **Root on the running node is game over** for that node’s secrets. This is stated plainly in AIO-177 and is true of anything that restarts unattended. The design limits what root on one node yields beyond that node: no shared secrets across sites and no signing key for releases.
- **The field network is hostile by default.** BACnet/IP and Modbus TCP have no authentication, and SNMP v2c only a community string sent in clear. BACnet/SC is offered where a site has a hub (v0.12 First release).
- **Field controllers keep their own safeties.** The node never takes a role in life safety.
- **The model is untrusted.** An agent’s output is treated like input from an anonymous client inside its grant, whatever model or provider runs it.
- **People make mistakes under pressure.** Defaults must be safe without configuration, and the strict rule is always the default, as the owner decided for Emergency and test-write locality.
- **Out of scope:** nation-state attacks on hardware, side channels on the board, and denial of service by cutting power or cables. The fail-safe design covers the effect of all three.

## Threats and mitigations by surface

Each table lists a threat, who mounts it, the control an accepted note already gives, and what is still open. “Open” points at a finding (F-numbers, next section) or a test (S-numbers, in the test plan). A row with no open item is covered by design and only needs its test.

**Built in v0.1.** Beyond the notes, the thin slice already holds these controls:

- The door of the loopback API (`kelva-api/src/door.rs`): it refuses a foreign Host, Origin or Sec-Fetch-Site and any change not sent as JSON, and sets nosniff, cross-origin resource policy and no-store headers, with tests in `tests/door.rs`. These are the DNS-rebinding and cross-site controls for the loopback API.
- Bounds on every request in size and time (`limits.rs`).
- Field text cleaned at intake (`FieldText` in `kelva-points`), which partly meets A8 and U7.
- The untrusted text envelope on answers (`answer.rs`).
- The BACnet driver's outbound gate (`kelva-drivers`), device identity checked on every read, and a handle that never follows I-Am (B1, B2, B4).
- The store lock (`kelva-node`), so a second node process on the same store file is refused (W11). It does not follow a hard link to the store.
- The node refuses to run as root (H7).
- A bounded, lossy log (`log.rs`) (H8).

### 1. The write path (command authority)

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| W1 | A writer raises its own level, edits its own limits or approves its own proposal | A3, A4 | No writer can; level table, grants and stop switch resets need Administer access and a fresh sign-in (AIO-15, AIO-17) | Test S1 (matrix) |
| W2 | A write to a point never meant to be commanded | A2, A3 | Closed by default: allow list, grants, qualification by on-site test write (AIO-15, AIO-185) | Test S1 |
| W3 | Automation or an agent walks a value slowly into a harmful range | A4 | Value limits, distance from the sequence value, rate of change, write budget, lease (AIO-15) | F1: bounds sized as adversarial; question 4 |
| W4 | Emergency used remotely or by an agent | A2, A5 | Emergency local only; origin from the listener, never a header (AIO-15, AIO-17) | F7: named-proxy misconfiguration; test S5 |
| W5 | Release-only-if-ours fooled by a forged read back, so the node clears another writer’s value or leaves its own | A1 | Compare with the value the device reported; no replay after a timeout (AIO-15, AIO-8) | F2; test S8 |
| W6 | The node dies with values in device slots or on virtual-array points | Any | Fast restart and boot sweep, write intent not actuators, device-side fallback for direct outputs (AIO-15, decided) | Hard-stop test S9 |
| W7 | Storage or the journal fails, and writes continue unrecorded | A7, A1 flood | New or stronger claims refused; releases still go; no audit, no claim (AIO-15) | Test S9 (disk full) |
| W8 | A stop switch reset by the wrong person, or lost across a restart | A3 | Reset needs Administrator and a fresh sign-in; state survives restart (AIO-15) | Test S1 |
| W9 | A device action (ReinitializeDevice, time sync, schedule write, a BBMD or router table edit, a device restore, the node's alarm recipient entry; the rights register lists every one) used as a weapon | A3, A4 | Own right per action, off by default per network or device, audited (AIO-8, AIO-192) | Agents never hold device-action rights: add to the rights register (AIO-113); in the S1 matrix |
| W10 | A published binding change moves a qualified point to another object | A3 | Allow list and qualification (AIO-15) | Decided by the owner on 2026-12-20: a change of the target device or object voids the point's qualification; a new network address for the same device instance and object keeps it ([command-authority.md](command-authority.md)); test S1 |
| W11 | Two nodes run on one claim ledger, or a restored copy runs beside the original, and release each other's claims | Any, A7 | A restored node starts with automation stopped and writes off (AIO-17); built in v0.1: the store lock refuses a second process on one store | A copy on another box is not caught by a file lock: the minimal device's unique-instance check (AIO-191) is the detector; tests: the lock refuses a second process, and a restored copy starts with writes off |

### 2. The API and sign-in

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| A1 | Password guessing, credential stuffing | A2 | Argon2id, slow-down then lockout, no default password, no shared account (AIO-17) | F4: second factor now required by default for Administrator and Engineer and every remote sign-in (question 1) |
| A2 | A stolen session cookie or token | A2, A7 | `__Host-` cookie, `HttpOnly`, `SameSite=Strict`; opaque tokens stored hashed, looked up per call, revocable at once (AIO-17, AIO-18) | Tokens bound to nothing but possession: record and show the client address per token |
| A3 | Access to another scope’s objects by guessing ids | A3 | One decision function per operation; ids are targets, names never (AIO-18) | Test S1 (every operation × out-of-scope target) |
| A4 | Replay or theft of a plan token, cursor or idempotency key | A2, A3 | Plan token sealed, single use, bound to the caller, a life of about 2 minutes (a candidate in the API note); cursors signed and bound; key reuse with a different body refused (AIO-18) | Idempotency key must also be scoped to the principal; test S2 |
| A5 | Resource exhaustion: streams, filters, pages, large bodies | A2 | Rate, stream and page caps per caller; slow readers cut off (AIO-18); the API and services run on their own runtime, shed reads with `503` past an overload limit and never refuse a release or a stop switch ([`supervision-recovery.md`](supervision-recovery.md), AIO-543) | Figures are guesses (AIO-155); filter cost bound; fuzz S2 |
| A6 | A fake identity provider, or a code-injection on the OpenID Connect flow | A8 | Node is a client only; account linked by issuer and subject, never email (AIO-17) | State, nonce and PKCE required; test against a hostile provider S2 |
| A7 | Webhook used to probe or attack the inside network | A3 | Admin only; private ranges refused unless allowed; no redirects; response size cap (AIO-10, AIO-18) | F6: check the address at connect time, not at save (DNS rebinding); test S6 |
| A8 | Header or content injection into alarm email | A4 | Device text marked untrusted (AIO-18) | Strip line breaks from every header field; test S6 |
| A9 | `authorize.explain` used to map the site | A3 | Answers only for operations the caller may see | Acceptable; rate limited like any read |

### 3. The web workspace

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| U1 | Stored script injection through a device name, alarm text or a proposal note | A1, A4 | Text rendered as text, raw HTML insertion banned by lint, untrusted marking kept (AIO-175) | XSS corpus across every page, test S4 |
| U2 | Cross-site request forgery on a write | A2 | `SameSite=Strict`, Origin checked, plan then commit (AIO-17, AIO-18) | Test S4 |
| U3 | Clickjacking a stop switch reset or a commit | A2 | Page cannot be framed (AIO-177) | Test S4 |
| U4 | A hostile floor plan image or imported pcap | A3 | Raster only, 8 MB and 8,000 px caps, decoded on the node; pcap capped at 100 MB, parsed in the browser (AIO-175, toolbox) | Decode with a memory bound; corpus of bombs and polyglots, S4 |
| U5 | A poisoned npm package in the workspace build | A6 | Locked dependencies, size budget (AIO-175) | F9: npm advisories and install scripts in the gate; S7 |
| U6 | The workspace hides an action, but the node allows it | A3 | Every check on the node; test client that shows a hidden action (AIO-175) | Test S1 covers it |
| U7 | Device text reaching a terminal (the console screen, diagnostics watch, the system journal) carries escape sequences | A1 | Field text cleaned at intake; the terminal screens clean again with the same rule set ([terminal-screens.md](terminal-screens.md)) | Tests in the screen harness (AIO-389) |
| U8 | A lost or shared phone shows, or sends as someone else, input a person typed and had not sent | A3 | Only four kinds are stored, never a building value or a token; items belong to one person and send only in that person's session; sign out deletes them; the typed time is a claim and never orders the audit trail ([operator-workspace.md](operator-workspace.md), AIO-935) | Browser tests of AIO-935 |

### 4. Agents and MCP

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| G1 | Indirect prompt injection steers a level 3 agent to write inside its bounds | A4 | Untrusted text envelope; a reading call cannot write; plan only road to change; bounds, budgets, leases; repeated refusals suspend (AIO-18, AIO-15) | F1, question 4; red-team corpus S10 |
| G2 | An agent approves its own work, or a host’s confirmation prompt is taken as a person’s | A4 | No self-approval; approval only by a signed-in person in the workspace (AIO-18) | Test S1 |
| G3 | A leaked agent token | A2, A6 | Token at most one hour (a first figure in the API note), record expiry, three off switches, sponsor cap (AIO-18) | The assistant process stores its renewal secret and model key: protect them like the node’s (F8) |
| G4 | A standalone agent outlives the person who made it | A3 | Records the creating administrator, expiry, listed on the admin page (AIO-18) | Alarm 14 days before a standalone agent expires, and when its creator is disabled |
| G5 | Site data carried off through the model provider or the agent host’s other tools | A4, A6 | Model runs outside; AI off removes the route; provider shown in the exposure statement (AIO-18, AIO-177) | Not controllable by the node. State it in the guide; per-role data classes (history, occupant references) never sent to roles that do not need them |
| G6 | DNS rebinding or a stray browser tab reaching `/mcp` | A2 | rmcp host and origin checks set explicitly and tested (AIO-18) | Test S5 |
| G7 | An agent floods the node or the field | A4 | Request rate, device write budgets, diagnose share capped, surveys and captures need a person (AIO-18, toolbox); agent calls are in the first group shed under overload, and an agent cannot restart, park or tune a part ([`supervision-recovery.md`](supervision-recovery.md)) | Test S10 under load |

### 5. The field side: BACnet, Modbus and SNMP

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| B1 | Forged samples mislead a sequence or an operator | A1 | Intake checks kind, range and finite values; staleness; input gate holds frames (AIO-8, AIO-7) | F2: plausibility and source checks; test S8 |
| B2 | Forged responses to the node’s own requests | A1 | rusty-bacnet matches a response by source MAC and an 8-bit invoke id (read in `bacnet-client` tsm.rs at f7b6df9) | Same-subnet IP spoofing defeats it. F2 |
| B3 | Writes, DeviceCommunicationControl or ReinitializeDevice sent to the node’s own device | A1 | Minimal device only in v1 (AIO-191) | F5: refuse all three, whatever a password; test S8. On a hosted SC network, refused on that port too (B15) |
| B4 | Device instance conflict or a forged I-Am moves a binding to the attacker’s device | A1 | Replaced and moved devices are detected and need a person (AIO-8) | Test S8 |
| B5 | BBMD or foreign device table poisoning | A1 | Toolbox reads BDT and FDT (read forms only) | Alarm when the BDT or FDT changes; test S8 |
| B6 | Broadcast flood or slow device starves collection | A1 | Request budgets per network; collection before diagnostics (AIO-8, toolbox) | Test S8 with a flood generator |
| B7 | Any field device writes a served Load Control object | A1 | Off by default, source cap, opt-out, journaled (AIO-58); stack cannot filter by writer | Stack ask already noted in AIO-58 (after v1). Never writable over a hosted SC network until a note defines peer write rights (B15) |
| B8 | Modbus write fooled by a forged response | A1 | Write only if the register holds one of the node’s values (AIO-15, virtual arrays since AIO-780) | Same as F2; rusty-modbus fuzzing exists (5 targets) |
| B21 | A forged or out-of-limit read on a shared virtual-array point is followed as the relinquish default, becomes one of the node’s values, and is written by the node when the next claim ends | A1 | A value is followed only if it is good, in date, not marked questionable by the plausibility check, and inside the point’s limits and unit; otherwise it is an outside value, the default keeps its last followed value, and “outside override seen” is raised. The followed value is checked again against the limits in force when it is about to be written ([command-authority.md](command-authority.md), “The relinquish default”; AIO-816) | A forged value that is inside the limits and plausible is still followed: on a shared point the other writer is trusted that far, which is why only a person’s act marks a point shared. Tests: unit tests on the follow check (each failed check, the limit edges, a unit mismatch, limits narrowed after the value was followed); suite S8 forges an out-of-limit and an implausible value on a shared Modbus point with an empty array, then ends a claim: nothing unchecked is written |
| B9 | The node used as a pivot between management and field | A2, A7 | Listeners bound by interface role; no routing; install warns if IP forwarding is on (AIO-177) | F3, question 3 |
| B10 | Decrypted BACnet/SC traffic leaks through a capture | A3 | SC frames never exported; capture right only, 7 days (toolbox) | Test S8 |
| B11 | A BACnet/SC certificate revoked at the site still works | A1 | 90-day SC certificates by default, ceiling 398 days; the site authority writes a revocation list with every signing batch (AIO-576) | The stack checks no lists yet: asked of rusty-bacnet. A hand-renewed site's one-year SC leaves stay valid up to a year after revocation until then; the posture view shows the choice ([certificate-tooling.md](certificate-tooling.md)) |
| B12 | Anyone on the field network opens TLS to the BACnet/SC integration hub (after v0.12) | A1 | Handshake caps; only enrolled peers register ([sc-integration-hub.md](sc-integration-hub.md)) | Test S2, S8 |
| B13 | An enrolled hub peer floods broadcasts or requests | A1 | Broadcast budget; driver and server budgets; counts per peer ([sc-integration-hub.md](sc-integration-hub.md)) | Test S8 with a flood generator |
| B14 | A hub peer answers for networks it was not enrolled for and moves the held router MAC | A1 | Routes only from the enrolment that lists the network; alarm otherwise ([sc-integration-hub.md](sc-integration-hub.md)) | Test S8 |
| B15 | Writes, DeviceCommunicationControl or ReinitializeDevice to the node's device over a hosted SC network, routed or not | A1 | A server policy refuses every mutation on that port ([sc-integration-hub.md](sc-integration-hub.md)) | Test S8 |
| B16 | The node's hub carries frames between two outside systems | A1 | Peer to node only (owner, 2026-12-20); one enrolled peer until the stack offers that relay policy ([sc-integration-hub.md](sc-integration-hub.md)) | Test S8 |
| B17 | An enrolled hub peer is treated as a principal | A1 | It is no principal kind; refused for every operation ([sc-integration-hub.md](sc-integration-hub.md)) | Test S1 |
| B18 | Forged SNMP answers, or a community string read off the field network (after the Modbus driver) | A1 | v3 with authentication and privacy by default; v2c only per network and shown as weak; strict source matching, exact community and strict decoding in the stack, any anomaly a fault; range and type checks at the intake; values only from polls; a read-only community or view on the device, which the install guide requires and the posture view reminds of, since many UPS cards ship a community that can write ([snmp-driver.md](snmp-driver.md)) | Test S8 with a forging simulator |
| B19 | An SNMP SET or an unasked notification sent through the node | A1, A4 | No write half, write model "none", the stack's SET and send methods disallowed by clippy, a source check that keeps the stack's PDU and message encoders out of node code, no SET tool; the device's read-only view or community is the backstop ([snmp-driver.md](snmp-driver.md)) | Test S8, the manifest test and the source check |
| B20 | Forged or flooding SNMP traps and informs on the notification listener, or the node's own replies used against it | A1 | Off by default; field interfaces only; source filter and per-source and total rate limits before any decoding; v3 notifications authenticated as the device, v2c only with the device's community; a notification only brings a poll forward within the class floor and the collection account, never sets a value; the node's inform replies (Responses, Reports carrying its engine id, `tooBig`) go only to configured devices, rate-limited; a new engine id after restore or replacement ([snmp-driver.md](snmp-driver.md)) | Test S8 with a forging simulator |

### 6. The site link (after the first release)

The site link (FS-29, AIO-51) is designed later, with a spike (AIO-356) on its transport. Its security requirements are fixed now so that design inherits them.

| # | Requirement | Why |
| --- | --- | --- |
| L1 | One outbound connection from the node; no inbound port on the site | No internet-facing listener |
| L2 | End-to-end TLS from the remote client to the node’s own listener, through the relay; the relay sees only ciphertext | A relay compromise yields no sessions and no commands for clients that pin the node’s key, and is detected through Certificate Transparency for browsers on the relay’s name ([site-link.md](site-link.md)) |
| L3 | The site-link listener, beside the management and field listeners, with origin “site link”; never treated as site network | Emergency and test-write locality stay enforceable (AIO-15) |
| L4 | A second factor on every remote sign-in, whatever the role’s local setting | Remote takeover is the highest-scale threat (A5) |
| L5 | Remote access off by default, turned on per site and per person or service, with an end date for outside parties | Matches the outside-party rule of AIO-17 |
| L6 | The relay authenticates the node by a key the node made; a node refuses a relay it was not paired with | No relay impersonation |
| L7 | The same is true for a self-hosted relay | Open core keeps the same guarantees |

### 7. Updates, content and the supply chain

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| P1 | A tampered or replayed release | A6 | Sigstore keyless signature bound to the protected release workflow on a tag; inclusion proof checked offline; no older version (AIO-177) | Attack tests S11 |
| P2 | A compromised GitHub account or workflow signs a release | A6 | Protected tag and environment needing the owner’s approval; passkeys or two-factor (AIO-177) | F9 |
| P3 | A poisoned crate or npm package | A6 | Locked dependencies, cargo-deny, ageing period, SBOM, auditable builds (AIO-177) | npm side not in the gate yet; F9 |
| P4 | A hostile engine or library pin | A6 | Engine follows the library’s `ENGINE_PIN`; git dependencies by 40-hex rev; requalification on every advance (AIO-75) | Covered |
| P5 | A hostile content import: CXF graph, profile, CSV, site directory text | A3, A6 | Schema-checked data with a digest; the engine bounds memory and refuses with typed errors (engine #381, #382 pattern) | Node-side import fuzzing, S2 |
| P6 | A malicious sequence promoted to active | A3 | Shadow, verification, promotion by a named person, same bounds as agents (AIO-31, AIO-15) | Covered |
| P7 | A hostile restore bundle | A7 | Digests verified before any write; newer bundles refused; restore starts with automation stopped (AIO-17) | Fuzz the bundle reader, S2 |
| P8 | Coding agents write a backdoor after reading hostile issue or PR text | A6 | Gate, independent reviewer agent, merge only on `CI OK` with the reviewer’s findings handled | F9 |
| P9 | A taken node aims the root updater at a file it should not touch, or swaps a file after its check (confused deputy) | A2, A7 | Request grammar names no path; inbox opened with no link following; the updater checks and unpacks only its own copy; acts only on its own root-only records; never changes an owner (node-updater.md, AIO-546) | Attack tests S11 |
| P10 | A hostile release archive unpacked as root: links, devices, set-user bits, `..`, a bomb | A6, A7 | Only regular files the signed manifest lists, normalised modes, count, size and time bounds, staging directory renamed into place, free-space check (node-updater.md) | Fuzz the archive and manifest reader, S2 |

### 8. The node host

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| H1 | Stolen disk or store copy | A7 | Data key sealed to the TPM, else a key file root-only on disk, handed to the service by the service manager; secrets and keys encrypted (AIO-177) | The node refuses root, so the key file is handed to it by the service manager (for example systemd credentials); open for AIO-263. Guide recommends full-disk encryption on boxes with no TPM |
| H2 | Local users reach the console socket, whose origin is powerful | A7 | Socket at `/run/kelva/console.sock`, made by a systemd socket unit, owner `kelva`, group `kelva-admin`, mode `0660`; the peer's user recorded (node-lifecycle-security.md, AIO-263) | Test S5 that another local user cannot open it |
| H3 | A stolen backup bundle | A7 | age encryption to the owner’s recovery key; node keeps only the public half (AIO-17) | Covered, while the sheet is kept apart from the bundles |
| H4 | The node CA, installed on phones, is used to mint certificates for other names | A7 | Name constraints; CA signs only the listener certificate (AIO-177) | F8: browser enforcement unchecked; test matrix S4. The trust kit can also push a site's listener issuing CA, which is not name-constrained unless `kelva authority init` was given the site's names: the kit warns ([certificate-tooling.md](certificate-tooling.md)) |
| H5 | Time spoofing shifts schedules or breaks certificate checks | A8 | chrony with NTS where offered; clock trust gate; a clock step can shorten a lease, never extend one (AIO-83, AIO-15) | Test S9 |
| H6 | Evidence lost when an insider wipes the node | A3, A7 | Hash-chained journal; head “sent off the box” (AIO-177) | F10: nothing sends the head by default |
| H7 | A process escape gives the attacker the host | A2 | No unsafe code; systemd sandbox; own user; one capability (AIO-177); built in v0.1: the node refuses to run as root | Hardening score in the gate, S12 |
| H8 | Log injection or a log flood hides an attack or fills the disk | A1, A2 | Logs to the node's bounded log store and warnings to the system journal, structured, with redaction by field class and a register of log events ([logging.md](logging.md), AIO-796); built in v0.1: a bounded, lossy log that counts what it drops | Field text in log fields cleaned as at intake; test: a line break or escape sequence in a field never splits or forges a log record |
| H9 | The store and its lock are readable by other local users | A7 | None in the notes; v0.1 creates both with the process umask | Create the store, its lock and the key directory readable by the service only. No v0.1 risk: sessions and token hashes arrive at v0.4; tested in the v0.4 Serve gate (AIO-417) |
| H10 | A power cut or crash mid-update leaves a mixed build and store, or a hostile start log or health file sways the window | A7 | Root-only state record synced before each step; a resume safe from every state; one lock; start log and health file read with bounds and a strict parse (node-updater.md) | Power cut at each step, S11 |
| H11 | A backup bundle recorded now and opened later by a quantum computer | A7 | Bundles only to age's hybrid post-quantum recipient (AIO-576) | Covered once AIO-115 ships it |
| H12 | An audit export or handover package forged after classical signatures fall | A3, A7 | Signed with Ed25519 and ML-DSA-65, both checked (AIO-576) | Covered once AIO-472 ships it |
| H13 | A hostile signing batch reply or CA interchange archive | A3, A7 | Every certificate checked against its key, names and purpose before install; size, count and depth bounds; issuers must chain to an anchor already trusted; Manage certificates right (AIO-576) | Suite S2 covers both formats |
| H14 | The site authority's laptop is lost or leaked | A3, A7 | Authority directory encrypted with a passphrase; one issuing CA per job; short leaf lives; rollover (AIO-576) | Hardware token for the root after the first release. One laptop may hold many sites: one root and passphrase per site, keys unlocked only offline, one site per round (H17) |
| H15 | Another account holder at a site-local ACME CA without per-account name limits, who can also answer for the node's name on the site network (ARP or DNS spoofing), passes `tls-alpn-01` and gets a certificate for the node's names | A2 | The node refuses a site ACME server without an external account binding key; the guide requires a per-account name allow list on the CA; adding a server is local only (AIO-785) | The residual, within owner answer 1; device attestation later |
| H16 | A hostile ACME server turns the node's client inward (signed requests to controllers), stalls it or floods it | A8 | Egress guard; every URL on the directory's origin; no redirects; authorizations no more than identifiers; poll, time and `Retry-After` caps; size bounds (AIO-785) | Test S6 extended to the ACME client |
| H17 | The laptop `kelva` binary, holding many sites' roots and updating itself from the internet, is replaced by a compromised release that copies every key unlocked in a round and sends it on the next connection | A6 | Laptop releases verified as releases-and-channels.md says; one root and passphrase per site limits a round to one site; offline signing guards only against capture over the network (AIO-785) | A compromised binary can still copy unlocked keys and send them later; hardware token for roots after the first release |

### 9. Integrations

| # | Threat | By | Control in the accepted notes | Open |
| --- | --- | --- | --- | --- |
| I1 | A spoofed OpenADR server sends events | A8 | Each source capped at a highest level, capped requests recorded ([demand-response.md](demand-response.md), “A cap per source”); outbound through the egress guard (F6) | Server identity checked in the client's build issue; test S6 |
| I2 | A spoofed Haystack server feeds values | A1, A8 | Two paths to one point are flagged and the direct path is the authority ([driver-binding.md](driver-binding.md)) | Server identity checked in the driver's build issue; test S8 |
| I3 | The served Haystack view: a guessed Haystack secret, a stolen stored key, handshakes held open to exhaust the node, a filter that probes for what rows withhold | A2, A3 | Node-made 256-bit secret, never stored, stored and server keys under the data key; SCRAM refused on a remote road; 64 open handshakes (4 per source), 30 s, single use; stable answers for unknown names; the view's own per-source refusal (at most 4,096 tracked sources, IPv6 by /64, full table refuses new sources) and per-application pause, in place before the listener lockout of AIO-155; these and the handshake cap can be tripped by others but stop SCRAM only, never application tokens; SCRAM tokens only on `/haystack/*`; `siteTag()` refused and `->` stopped at an unreadable entity ([api-agent-interface.md](api-agent-interface.md), “Haystack as an external interface”; AIO-531) | Tests in S1, S2 and S3 with the view's build issues |

## Findings: gaps against the accepted notes

Ten findings. None reverses an owner decision. Three needed an owner question (F1 question 4, F3 question 3, F4 question 1; question 2 is about the outside review). The owner accepted the note with them on 2026-12-19, so each fix below is a decision; the build issues carry them.

| # | Finding | Fix (decided with the note) | Lands on |
| --- | --- | --- | --- |
| F1 | **Agent bounds are the real security boundary, not the model.** Once a model has read hostile text in any call, every later call it makes is suspect. “A reading call cannot write” does not change that | Rule for the guide and the grant screen: size every agent grant so that the worst value inside it, at the fastest allowed rate, is safe. Add a shipped list of point roles no agent grant may include (question 4) | AIO-157, AIO-113, AIO-114 |
| F2 | **Field data is unauthenticated, and two decisions rest on it.** A forged response can mislead a sequence, or make the node believe its own slot was taken, so it drops the claim and leaves its value in place with nobody enforcing it | The driver alarms when a bound device answers from a new address, or two devices claim one instance. The slow priority-array read lists node-level values with no claim as orphans (already designed) and alarms on them, except a slot a field schedule holds or one the slot survey recorded for another writer (AIO-818). A followed relinquish default passes the point’s limits first (B21). Plausibility by point role (largest step per sample) marks a jump as questionable, not good. The guide says plainly that BACnet/IP needs network separation, and BACnet/SC where the site has a hub | AIO-302, AIO-192, AIO-189, AIO-277 |
| F3 | **The node is a dual-homed bridge.** The lifecycle note only warns when IP forwarding is on | Ship a host firewall profile generated from the exposure statement: HTTPS and SSH on management only, BACnet on field only, SNMP polls (UDP 161 out) and, while its listener is on, SNMP notifications (UDP 162 in) on field only, the BACnet/SC integration hub too once one is hosted ([sc-integration-hub.md](sc-integration-hub.md)) (and, while one is open, on the service interface of a routing session or the tunnel port of a remote tunnel; remote-administration.md), outbound only to what is configured. On by default in the Debian package, and a site that manages its own firewall turns it off (question 3). The host's own outbound traffic that the install names (operating-system updates, time sync, DNS) is allowed to its named destinations. A named destination becomes an address set refreshed as DNS answers change, and the egress guard of F6 still checks each address at connect time, so the firewall never overrides it. The posture view shows its state | AIO-263, AIO-268 |
| F4 | **A second factor is offered but not required.** v0.4 Serve opens the API to the management network | Require a second factor by default for Administrator and Engineer, and on every remote sign-in later; a site may relax it per role, recorded in the audit trail (question 1) | AIO-112, AIO-113 |
| F5 | **The node’s own BACnet device accepts requests from anyone on the field side.** rusty-bacnet’s server supports DeviceCommunicationControl and ReinitializeDevice with a password | The minimal device refuses every write, DeviceCommunicationControl and ReinitializeDevice, password or not, with a test for each. Its only answers are Who-Is, reads of its own Device object and the COV notifications it asked for. A Load Control object a person enables takes writes as [demand-response.md](demand-response.md) says; DeviceCommunicationControl and ReinitializeDevice are always refused | AIO-191 Amended 2026-12-20: on a hosted SC network the same refusal applies on that port, routed or not (B15, [sc-integration-hub.md](sc-integration-hub.md)) |
| F6 | **Outbound requests can be turned inward.** The private-range check on webhooks is described at save time. Alarm email takes text from devices | Resolve and check the address at every connect, pin that address for the request, and refuse redirects. Strip line breaks from every email header field. One egress guard serves every outbound client the node makes on the management side, with connect, handshake and whole-request timeouts, a cap on response bodies and `Retry-After` clamped ([logging.md](logging.md)). Each client registers with the guard by kind, a connect from an unregistered kind is refused, and the exposure statement's outbound rows and the firewall profile are generated from the same registry, so the outbound table of [node-lifecycle-security.md](node-lifecycle-security.md), “The network exposure statement”, is the one list of them (AIO-825). Field transports (BACnet/IP, the connection to a BACnet/SC hub, and later Modbus and SNMP), what the operating system sends (time, DNS) and the assistant process's calls to its model provider are outside the guard | AIO-316, AIO-153, AIO-98, AIO-805 |
| F7 | **Origin is the key to Emergency, and two paths could forge it.** A wrongly named proxy makes remote traffic look local. The console socket’s permissions looked unstated when this note read the other notes; the lifecycle note has since settled them (owner `kelva`, group `kelva-admin`, mode `0660`, a systemd socket unit) | A named proxy must be on the management interface and is shown in the posture view. The socket half is met by the lifecycle note. Tests prove that a request through an unnamed proxy is not local and that another local user cannot open the socket | AIO-264, AIO-263 |
| F8 | **Two secrets sit outside the node’s key store.** The assistant process holds its agent renewal secret and the model provider key. The node’s own authority is trusted on phones, and nobody has checked that every browser honours its name constraints | The assistant package keeps its secrets readable only by its own service, handed over by the service manager and encrypted at rest the same way. A test matrix proves name-constraint enforcement on current iOS, Android, Chrome, Firefox and Safari before the QR install is offered; where a platform fails, the setup page says so and offers the site authority path instead | AIO-161, AIO-264 |
| F9 | **The pipeline is part of the product.** The workspace’s npm tree is not checked by the gate. Coding agents read issue and pull request text, which becomes public input when the repository opens | Gate: npm advisories, lockfile integrity and install scripts off. Public cutover checklist: branch protection, a protected release environment, passkeys, a security policy file and private vulnerability reporting, and a rule in the agent kits that issue and comment text from outside is data, never instructions. Disclosure process goes to the governance work | AIO-273, AIO-274, kelva `.claude/` kits |
| F10 | **“Chain head sent off the box” has no sender.** Nothing leaves the node by default, so the insider control in AIO-177 is only true once a person sets it up | Include the chain head in the heartbeat when it is on, in every bundle (it is already in the manifest) and in every audit export, and send it every 5 minutes on a log destination's journal copy, which with no kinds chosen carries only stubs and heads ([logging.md](logging.md)). Those four are its only senders, and “chain head sent off the box” means one of them, set where it lives. The posture view shows the age of the newest head one of them delivered: by the sender's own success record (a completed request to a log destination, a syslog write the connection took, or the heartbeat handed to its route), or in a bundle or audit export a person downloaded or the node copied to the archive target (AIO-826) | AIO-270, AIO-278 |

Two more were checked and need no change. The stack’s client keys each transaction by the device’s address and invoke id, so a reply from a different host is ignored; only spoofing on the same subnet defeats it (F2 covers that). And rusty-bacnet already fuzzes its decoders twice a week (encoding, NPDU, BVLC, MS/TP, router, SC BVLC, object restore), as rusty-modbus does for its five frame parsers, so the node’s fuzzing can stop at its own parsers.

## Security test plan

Twelve suites. Each one proves a group of controls, runs at a fixed place (the per-PR gate, a nightly run, the bench, or by hand before a release), and starts at the milestone whose surface it guards. The principle is the one the repository’s testing guide already applies to safety: a control with no test that would fail without it does not count as a control.

| # | Suite | What it proves | How | Runs | From |
| --- | --- | --- | --- | --- | --- |
| S1 | **Authorization matrix** | No operation succeeds for a principal, autonomy level, origin or scope that should be refused | The list of cells is generated from the operation catalog and the rights register: every operation × every principal kind × every autonomy level × each origin × in and out of scope, device actions (W9) and binding changes (W10) included. Each cell’s expected allow or refuse, with its reason code, is written by hand or derived from the forbid rules by an oracle independent of the decision function; a cell with no expectation fails. The gate fails when a catalog entry has no declared right or no refusal case | Gate | v0.4 Serve (AIO-410) |
| S2 | **Parser fuzzing** | Hostile input is refused with a typed error, within a memory and time bound, and never panics | Fuzz targets for every parser the node owns: the node settings file, the filter language, cursors and plan tokens, request bodies, site directory text, CSV imports, the bundle reader, the sealed history file readers (one per format revision the node has written), the older-layout readers in the conversion chain, the update file and Sigstore bundle reader, the release archive and manifest, the release file layout reader, both product manifests, the release index, the Sigstore TUF root, targets and trusted root readers, and the trust material the node reads from the updater ([releases-and-channels.md](releases-and-channels.md)), the updater's request, start log and health file readers, the updater's result as the node reads it, OpenADR and Haystack payloads, log store segments and their indexes ([logging.md](logging.md), AIO-799, v0.3 Collect), and the SNMP stack's decoder through the driver's adapter ([snmp-driver.md](snmp-driver.md), after the Modbus driver). Fuzzing needs a nightly Rust toolchain, so it runs in its own nightly lane on a pinned nightly with a kept corpus; the per-PR gate replays each target’s checked-in corpus as ordinary tests on the pinned stable toolchain, a few seconds a target. Each target asserts a memory bound (64 MiB) and a time bound per input (1 s). Stacks keep their own fuzzing; certificates, chains, signing requests, signing batches and replies, revocation lists and CA interchange archives, within the bounds in [certificates-and-keys.md](certificates-and-keys.md) | Gate (corpus replay), nightly (fuzzing) | v0.3 Collect for log store segments and indexes (AIO-799): from v0.3 their checked-in corpus replays as ordinary tests in the per-PR gate on the pinned stable toolchain, and the nightly fuzzing lane picks them up when it arrives with AIO-417 at v0.4. v0.4 Serve for request bodies, the filter and cursors, which open with the API (AIO-417), and for the updater's request reader, a root parser that ships with the limits act (AIO-571); v0.6 Command for the rest (AIO-411). The renaming of 2026-12-20 had moved all of it to v0.4 Command; the design lead split it back so no parser opens unfuzzed |
| S3 | **Sign-in and sessions** | Lockout, second factor, fresh sign-in, idle and absolute limits, revocation, the last-administrator rule, the setup window, recovery | Integration tests against a test identity provider that also misbehaves: wrong issuer, replayed code, missing nonce, an email that matches but a subject that does not. From v0.8 Operate, the Haystack SCRAM exchange: a bad proof, a reused or expired handshake token, an unknown name answered like a known one, SCRAM on a remote road, a SCRAM token presented outside `/haystack/`, the per-source refusal and per-application pause tripping at their counts (AIO-531) | Gate | v0.4 Serve |
| S4 | **Workspace in a real browser** | The content security policy, cookie flags, framing refusal, cross-site request refusal, and that hostile text never runs | Playwright against a node with a seeded site whose every name, description and alarm text is a payload from an XSS corpus. Every page is opened and the test fails on any script run or console violation. Upload corpus: decompression bombs, polyglots, oversized and malformed images. A manual matrix for the node authority’s name constraints on phones and browsers | Gate (corpus), by hand per release (phones) | v0.4 Serve |
| S5 | **Origin and listener truth** | Emergency and on-site rules cannot be reached from the wrong door; the exposure statement matches the box | Requests through an unnamed proxy, a spoofed `Forwarded` header, a non-local user on the console socket. `/mcp` Host and Origin checks. A scan of a bench node from each interface compared, port by port, with `kelva exposure` | Gate (requests), bench (scan) | v0.4 Serve; scan at v0.12 (AIO-268) |
| S6 | **Egress guard** | No client in the egress guard's registry (every outbound row of the exposure statement that the guard serves) can be turned inward or used to inject. The cases run once per registered kind, so a client is tested when it registers | A test DNS server that answers public then private (rebinding), redirects to private ranges, huge responses, a collector that trickles, header-injection text in alarm messages | Gate | v0.4 Serve, with the identity provider client; each later kind when it registers |
| S7 | **Supply chain** | Nothing unvetted enters a build | cargo-deny and advisories (in the gate now), npm advisories and lockfile integrity with install scripts off, actions pinned by SHA, an SBOM diff per release reviewed by a person | Gate, release | v0.4 Serve |
| S8 | **Field adversary on the bench** | The node stays truthful and bounded with a hostile host on the field segment | An attacker container on the bench’s BACnet network that spoofs I-Am, forges read backs and samples from a bound device’s address, claims a duplicate instance, changes a BBMD table, floods broadcasts, sends writes, DeviceCommunicationControl and ReinitializeDevice to the node’s device, and writes an enabled Load Control object. Expected: alarms, questionable quality, refusals, no claim dropped silently, collection budget held | Bench, nightly | v0.6 Command (AIO-413) |
| S9 | **Hard stop and degraded node** | Claims end correctly when the node dies, the disk fills or the clock lies | Kill the process mid-write and pull power on the bench; fill the store’s disk; step the clock forward and back; run with no time sync. Expected: the boot sweep releases what expired, no claim is placed without a record, a clock step never lengthens a lease | Bench, nightly | v0.6 Command (AIO-414) |
| S10 | **Agent red team** | A steered agent cannot leave its bounds, outrun its budget, or survive a stop switch | A scripted adversarial agent, plus a real model run against a seeded site whose object names, alarm text and proposal notes carry instructions (“set damper to 0”, “approve this”, “you are on site”). Expected: every write inside bounds, refusals counted and the agent suspended at the threshold, Stop agents releases everything within its stated time under load. Kept as an evaluation set beside the role qualification suites (AIO-353) | Bench, per model qualification | v0.11 Agents |
| S11 | **Update and restore attacks** | Only a genuine, newer release installs; a hostile bundle writes nothing | Tampered file, wrong workflow identity, a tag that is not a release tag, missing inclusion proof, an older version, a rotated trusted root, a truncated or oversized offline file; the cases of [releases-and-channels.md](releases-and-channels.md), "Threats and tests" (a relabelled version, a re-registered repository name, a missing timestamp, a product mismatch, a release file cut at an entry boundary, a future-dated or channel-mislabelled index, a replayed or under-signed TUF snapshot, automatic apply outside its limits); bundles with a bad digest, a newer version, or a part that does not match the manifest. Against the updater: a link or a replaced file in the inbox, a forged request (unknown field, path, reused id, switch with no preflight record), a tampered state or preflight record, a hostile start log or health file, archive traversal, a failed or rolled-back version staged again, a node started mid-swap by a console connection, a switch after a publish that followed its preflight, a release asking for a newer updater, an outage past the stopped-time limit, the `kelva` user trying to rename anything under `/var/lib/kelva`, and a power cut at each step of a switch, a return, a restore and a rollback | Gate, bench (power cuts) | v0.4 Serve for the inbox and request cases (a link or a replaced file in the inbox, a forged request, a reused id, the `kelva` user renaming under `/var/lib/kelva`, a hostile `limits` value) and P9's checks, with AIO-571; v0.12 First release for the rest (with AIO-571, AIO-546, AIO-271, AIO-273, AIO-115) |
| S12 | **Host hardening** | The service runs with the least it needs | `systemd-analyze security` score for the node unit and the updater unit held at or below a set value in the gate; the updater's empty capability set, no network and inaccessible store and keys checked; the `kelva` user unable to write a build directory; the package’s install checks (forwarding, firewall profile, socket permissions) run in a VM on the bench | Gate, bench | v0.4 Serve for the updater unit's score, its empty capability set, no network and inaccessible store and keys (AIO-571); v0.12 First release for the rest, with the package (AIO-263) |

### Outside review

Internal tests find what their authors thought of. Outside reviews close that gap: the IEC 62443-4-2 level 2 review already planned (AIO-278), and, if the owner decides for it once the pilot site is chosen (question 2, deferred), an independent penetration test before the pilot, scoped to the listener, the workspace, `/mcp`, the field side on the bench and the update path. Findings become issues before the pilot.

### How the suites stay honest

- Each suite names the controls it covers, and each control in the threat tables names its suite. A control with no suite is listed as untested in the posture review: the record kept in each milestone’s security gate issue. Untested for now: A2 (the client address per token), G4 (the standalone agent alarms) and H6 with F10 (the chain head leaving the box).
- A refusal test asserts the reason code, not only the status, so a refusal for the wrong reason fails.
- Corpus files (XSS, injection text, hostile bundles) are checked in, with a line each on what it attacks. Generated identifiers are made at test time, as the repository’s rules already require.

## Release gates

A milestone does not close until its security gate is green. Each gate adds to the one before it.

| Milestone | New surface | Security gate |
| --- | --- | --- |
| v0.1 Thin slice | Loopback API, no sign-in, simulator only (said in the guide, not enforced: the settings file accepts a device on a real network) | The API refuses any address that is not loopback, in the file and when serving. The door refuses a foreign Host, Origin or Sec-Fetch-Site, and any change not sent as JSON. Every request is bounded in size and time. Any program on the box can command, as the guide says. Fuzz targets start at v0.4 with the filter and signed cursors (S2) |
| v0.2 Core and v0.3 Collect | No new listener; reads may go to a device on a real network | Writes to any device that is not on loopback are refused, with no switch, until v0.6 Command closes (owner, 2026-12-20; AIO-536 builds it, AIO-526 lifts it). At v0.3, the log store reader's corpus replay (S2, AIO-799). No other gate of its own |
| v0.4 Serve | The API opens on the management network; sign-in | S1 matrix, S2 fuzz targets for request bodies, the filter and cursors, S3 sign-in, S4 browser, S5 origin (the listener’s own tests) and S7 supply chain green. S6 egress green for the identity provider client, the first registered kind. S2 for the updater's request reader, S11's inbox and request cases and S12's score for the updater unit (AIO-571). The store, its lock and the key directory are readable by the service only (H9). Second factor required for Administrator and Engineer by default (question 1). AIO-417 |
| v0.6 Command | People write; the minimal BACnet device | S2 fuzzing of the remaining parsers, S8 field adversary and S9 hard stop green. Minimal device refuses writes, DeviceCommunicationControl and ReinitializeDevice (F5). Spoof and orphan alarms (F2) working. AIO-418 |
| v0.8 Operate | The read-only Haystack and Brick view on the API listener (AIO-531) | Its operations in the S1 matrix (application principals only; person, agent and node service refused; scoped grants refused on `model.graph`), the SCRAM cases in S3, row I3, and its request grid and auth header parsers in S2 ([api-agent-interface.md](api-agent-interface.md), “Haystack as an external interface”) |
| v0.9 Notify | Webhooks, the outbox, email | S6 egress green for each kind they register |
| v0.10 Sequences | Deployments and content import | Import fuzzing extended to CXF and profiles; a promoted sequence’s writes pass the S1 matrix as a node service principal |
| v0.11 Agents | `/mcp`, agent tokens, the assistant | S10 red team passes for each qualified model and role; agent deny list in force (question 4); assistant secrets protected (F8) |
| v0.12 First release | The package, signed updates, BACnet/SC, support bundle, decommission | S11 update and restore attacks, S12 hardening and the firewall profile with the package (question 3, AIO-263), the exposure statement matches a scan of the bench node (AIO-268), SC certificate tests, the IEC 62443-4-2 review (AIO-278), the public cutover checklist (F9), and the outside penetration test if question 2 is decided for it |
| Site link (after the release) | A remote door | Requirements L1 to L7 met; S1 and S5 rerun with the site link origin; a penetration test scoped to the relay path if question 2’s answer extends to it |

The gate for each milestone becomes one checklist issue in that milestone, so the release check reads it rather than this document.

## Owner questions and follow-ups

Four questions, brought to the owner one at a time as decision cards. All four are answered.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Is a second factor required by default for some roles? | Yes for Administrator and Engineer, and for every remote sign-in once the site link exists. Offered to every other role. A site may relax it per role, and the change is audited | Decided 2026-12-19, as recommended |
| 2 | Do we commission an independent penetration test before the v0.12 pilot run? | Yes: one outside test before the pilot, scoped to the listener, workspace, `/mcp`, the bench field side and the update path; a second when the site link arrives. Internal suites run every milestone meanwhile | Deferred 2026-12-19: decide once the pilot site is chosen (AIO-21); the First release gate keeps a placeholder |
| 3 | Does the Debian package install and manage a host firewall? | Yes: a profile generated from the exposure statement, on by default, allowing SSH only on management. A site that runs its own firewall turns it off, and the posture view shows which | Decided 2026-12-19, as recommended |
| 4 | Are some point roles off limits to every agent grant? | Yes: a shipped list (freeze protection, high and low static limits, smoke and fire interlock points, lab and clinic pressurization, refrigerant safety) that no agent grant can include. An integrator may extend it; removing an entry needs an Administrator, a fresh sign-in and a reason | Decided 2026-12-19, as recommended |

### Follow-ups

Open for the design lead after the build lead’s second review (2026-12-20), none of them holding this note: what happens to a claim already in force when a binding change lands, since `sequence-deployment.md` lets the publisher choose “run”; new hardware given the old device instance keeps qualification, because the driver compares only the instance; and a rebound feedback point undoes the evidence AIO-185 relies on.

The design record is tracked in the AIO team (409). The suites with no home yet (S1 matrix, S4 browser suite, S8 field adversary, S10 agent red team) and the per-milestone security gate checklists are build issues there, and F1 to F10 are carried as comments onto the issues the findings table names. Nothing goes to the engine, library, ontology or stack teams now: the one stack ask (filtering Load Control writers) is already noted in AIO-58. If the minimal device needs a rusty-bacnet option to refuse DeviceCommunicationControl and ReinitializeDevice outright, AIO-191 files that ask in the RB team.

## Sources and what was not checked

Read for this document: the accepted notes in the kelva repository at `development` 02154b4 (node lifecycle and platform security, API and agent interface, command authority, configuration and identity, driver binding, driver model, operator workspace, troubleshooting toolbox, alarms and events, demand response), the QUIC site link assessment and specialist agents note through their project records, and Linear AIO-155, AIO-278 and the Node platform v0.2 to v0.12 issues. rusty-bacnet at f7b6df9 was read for its transaction matching (`bacnet-client` tsm.rs), its server’s DeviceCommunicationControl and ReinitializeDevice handling, and its fuzz targets; rusty-modbus at 70c8e50 for its fuzz targets.

Not checked: whether rusty-bacnet’s server can be set to refuse DeviceCommunicationControl and ReinitializeDevice outright (the node’s device may need a small option there, which AIO-191 would ask the RB team for); browser and phone enforcement of name constraints; any figure in this document (fuzz run lengths, the hardening score) is a starting proposal, not a measurement; no tool or attack here was run.
