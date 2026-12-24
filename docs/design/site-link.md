# Design note: the site link

Status: all seven owner questions answered on 2026-12-20, each as recommended; the owner accepted the note on 2026-12-20. Question 8, raised in the build lead's review, was decided the same day.

**Amended by [logging.md](logging.md) (AIO-796, owner, 2026-12-20).** Question 1's pull rule has one scoped exception: log destinations and the journal copy may push, over OpenTelemetry or syslog, from the log store or the journal by the node's own cursor, through the egress guard. Every other copy off site still pulls (a second exception follows, below). The owner confirmed the exception as the industry's practice for logs.

**Amended by the alignment review (AIO-135, owner, 2026-12-20).** A second scoped exception: the node copies sealed history files, and scheduled bundles (added 2026-12-21, owner, AIO-827), to the archive target that the site names, its own or one that somebody else runs for it (a mounted path or an S3-compatible bucket, [histories.md](histories.md), "Archive targets and hosted retention"), verified by digest and through the egress guard. Every other copy off site still pulls. A hosted retention service either reads by cursor or is that one target (owner, 2026-12-24).

**Amended by the building occupants review (AIO-51, owner, 2026-12-21).** Occupant requests may cross the link under a setting of their own, off by default, while every other write stays off ("Control in").

Design only: nothing here is built or
measured, and every timing and count is a starting value for the bench to confirm.

The site link lets people, agents and services off site reach a node without a VPN and without an
inbound port. It is one outbound connection from the node to a relay. Everything that crosses it is
an ordinary client of the node's own HTTPS listener, with end-to-end TLS through a relay that sees
only ciphertext. It ships after the first release (decided 2026-12-20); remote work before then
runs over the VPN roads of [remote-administration.md](remote-administration.md), under the same
rules.

- **No new surface.** The link carries the API, the event stream, `/mcp` and the workspace, and
  nothing else listens behind it.
- **Data out is a pull by cursor,** with two scoped push exceptions: log destinations with the journal copy, and sealed history files and scheduled bundles to the archive target that the site names, its own or one that somebody else runs for it (amendments above). Anything else off site reads the journal, the stream and sealed
  history files through the link and resumes from its own cursor. The node keeps every record
  durably, so an outage only grows the reader's lag.
- **Control in stays inside command authority.** Writes through the link are a site setting, off by
  default. When on, they pass every check a remote write passes. Occupant requests have a narrower
  setting of their own, also off by default.
- **Post-quantum key exchange from the first build**, and a link key of its own, made at pairing on
  site.

## What this note builds on

| Settled | Where |
| --- | --- |
| The outbound site link and a self-hosted relay are open; a hosted relay is a separate service | AIO-51 |
| QUIC first on UDP 443 with a required WebSocket over TLS fallback on TCP 443; a bench spike chooses the QUIC library and may drop QUIC if its burden outweighs its use | AIO-51, AIO-356 |
| A blind relay with end-to-end TLS to the node; the node holds a certificate for its relay name, obtained by a delegated ACME DNS challenge, and watches Certificate Transparency for it | AIO-381 |
| Writes through the site link are a site setting, off by default | Decided by the owner on 2026-12-19 (AIO-51); scoped in "Control in" below |
| Emergency stays local; restore is refused remotely | [command-authority.md](command-authority.md), owner question 8; [configuration-identity.md](configuration-identity.md), case 35 |
| Requirements L1 to L7 | [threat-model.md](threat-model.md), section 6 |
| Origin remote, road `site-link`; the remote flag on grants; access windows for outside parties | [remote-administration.md](remote-administration.md) |
| History off the node is a manifest cursor and a fetch by digest | [histories.md](histories.md) |
| The event stream resumes from the node's one journal by the journal's id and a sequence number | [api-agent-interface.md](api-agent-interface.md) |
| Agent writes carry a lease of at most 60 minutes, released by the node when not renewed | command-authority.md, Leases |
| `/mcp` admits agent principals only; remote calls need the remote flag | [agent-experience.md](agent-experience.md) |
| The key register (`ky_`), the Manage certificates right, the safety group "Certificates and cryptography", trust anchors by purpose | [certificates-and-keys.md](certificates-and-keys.md) |

## Two layers

| Layer | Ends | Authenticated by | Carries |
| --- | --- | --- | --- |
| Outer tunnel | Node and relay | Node: the site-link key. Relay: the key the node pinned at pairing, and its public certificate | Streams, keepalives, and the relay's note of each client's address (recorded, never trusted) |
| Inner session | Client and node | Node: its relay-name certificate. Client: sign-in, agent credential or service credential | HTTPS API, event stream, `/mcp`, workspace, history files |

1. **The node dials out.** The link task opens one QUIC connection to the relay name it was paired
   with, on UDP 443, and both ends authenticate.
2. **A client dials the relay name.** A browser, an agent host or a service opens TLS to the
   node's name under the relay's domain on TCP 443. The relay reads only the server name in the
   client hello.
3. **The relay opens a stream** on the node's tunnel for each client connection and copies bytes
   both ways. It never holds a session key.
4. **The node terminates** the client's TLS on its site-link listener, which sits beside the two listeners of
   [node-lifecycle-security.md](node-lifecycle-security.md), with origin remote and road
   `site-link`. Sign-in, the second factor, the remote flag, access windows and every Cedar check
   apply as for any remote session.
5. **When UDP is blocked**, the node carries the same QUIC packets over one WebSocket to the relay
   on TCP 443 (decided 2026-12-20, owner question 2). Nothing above step 1 changes.

The relay can route, count and drop. A relay compromise yields no sessions for clients that pin
the node's key, which our own clients do, and is detected through Certificate Transparency for
browsers on a name in the relay's domain ("The relay operator and the node's name", requirement L2).

The link carries only the listener's routes. The remote tunnels of [remote-administration.md](remote-administration.md)
(AIO-568; the BACnet foreign-device tunnel, after the first release) never ride it; carrying them
would be its own decision.

## The relay operator and the node's name

Whoever runs the relay controls the DNS of the relay's domain, so it can pass an ACME DNS challenge
for the node's name itself and end an inner session with a valid public certificate. That would
expose passwords, relayed second-factor codes, and passkeys bound to that name. Watching Certificate
Transparency only finds it afterwards.

- **Our own clients pin the node's key.** The `kelva` tool, the `kelva mcp connect` bridge and agent
  hosts check the listener key against the node's listener key statement (below) and refuse a
  session with any other key, whatever the certificate says.
- **A site may name its node in its own DNS zone**, pointed at the relay. The relay operator then
  cannot pass the challenge for that name, and the exposure closes for browsers too.
- **What remains:** a browser that reaches the node by a name in the relay's domain trusts whoever
  that domain's owner lets a public authority certify. For the hosted relay that is us; for a
  self-hosted relay, the site owner. Browser code cannot read a TLS key, so browsers are the named
  exposure. The node's Certificate Transparency watch is what detects a certificate it did not ask
  for.

The owner accepted that remaining exposure on 2026-12-20 (owner question 8): our own clients pin
the node's key, and a site's own name stays an option, not a requirement.

**The listener key statement.** Each time the node takes a new key for a listener certificate, the
relay-name certificate included, the node signing key signs a statement with both its algorithms:
the node, the listener's public key digest, the names the certificate covers, and a validity that
ends with the certificate. The node signs and publishes the statement before it serves the new
certificate, so during a renewal the old and new statements are both valid.

- **Where clients fetch it.** Every listener serves the node's current statements at
  `/.well-known/kelva/keys` without sign-in. The statement is checked by its signature, so the path
  it travels needs no trust.
- **How a client knows the signing key.** It records the node signing key once, on site or from
  something the node handed it: the `kelva` tool at setup on the console or the site network, an
  agent host from the credential file the workspace issues, which carries the node's signing keys. A
  rotation of the signing key is announced in a statement both old keys sign
  ([certificates-and-keys.md](certificates-and-keys.md)), and clients follow it.
- **Missing or stale.** A client that finds no statement for the key it was shown, or only one whose
  validity has passed, refuses the session, fetches the statements once more, and then reports the
  node as untrusted rather than falling back to the certificate.

## Transports

QUIC gives streams with their own flow control and priority, connection migration across an address
change, and one handshake for many sessions. The rest were weighed and set aside:

| Option | Why not the link |
| --- | --- |
| A message broker (MQTT) | The broker terminates TLS and sees every message, which breaks the blind relay. MQTT stays a protocol driver for later |
| gRPC | A second API beside the HTTP API, and the node would be the gRPC client for a call that starts off site |
| WebTransport | Built for a browser talking to a server; no browser talks to the node over the tunnel itself, and its HTTP/2 form is still a draft |
| HTTP reverse tunnels, MASQUE | Drafts with no maintained Rust implementation yet |
| A VPN | Already a remote road (`host-vpn`, `site-vpn`); the link exists so a site need not run one |

The spike (AIO-356) chooses between quinn with our own relay and iroh with a self-hosted relay, and
measures the WebSocket path at 2% loss and behind a TLS-inspecting proxy. Enterprise proxies often
block UDP 443, so the WebSocket path will be the normal path at many commercial buildings, not an
edge case. The spike also confirms that the chosen library lets the relay route a browser's TLS
connection by server name onto a stream of the node's tunnel, as the two layers need.

## Pairing and keys

**The site-link key** is a key record of its own (`ky_`, purpose "site link"): an Ed25519 and
ML-DSA-65 pair, with no certificate from the site authority. The node signing key never signs a
live challenge, so it signs one statement that binds the site-link key to the node, and a verifier
can chain the link key to the node's published keys. Rotating the link key is a re-pair.

**Pairing** (decided 2026-12-20, owner question 3):

1. The relay's operator issues a one-time pairing code (`kelva-relay pair` on a self-hosted relay).
2. An Administrator on site, at the console or in a site-network session, enters the relay name and
   the code. Pairing from a remote session is refused, like every other widening
   ([settings-and-rights.md](settings-and-rights.md), case 82).
3. The node makes the site-link key, sends its public keys and the signed statement, and pins the
   key the relay returns.
4. The relay's public certificate for its name must also validate, and its key must match the pin,
   so a mis-issued public certificate alone cannot impersonate the relay (requirement L6). A
   self-hosted relay meets the same checks (L7).
5. Unpairing narrows, so it is allowed remotely with a fresh second factor. Pairing again is local.

**Rights.** Pairing and unpairing need the Administer access right and a fresh sign-in; an agent may
never pair or unpair. Both are authority changes, and neither uses the confirm window of
[configuration-identity.md](configuration-identity.md): pairing is made locally and confirmed by the
first tunnel handshake inside 10 minutes, or undone by the link itself, and a start that finds a
pairing with no handshake yet undoes it; unpairing narrows and is applied at once, so the
session that asked for it may end without confirming.

**Relay key rotation.** The relay may publish a successor key signed by its current key with both
algorithms; the node checks both signatures, re-pins and audits the change, with no site visit. A
relay whose current key is lost or exposed cannot do this, and every node it serves pairs again on
site.

**Mutual authentication through an inspecting proxy.** After the outer TLS handshake, node and relay
each sign the other's fresh challenge with their pinned keys, Ed25519 and ML-DSA-65, and both
signatures are checked. A site whose proxy inspects TLS adds the proxy's authority as a trust
anchor with purpose "site link, outer tunnel only", under the Manage certificates right: added
locally only, removable remotely. The inner sessions never consult it, so the proxy sees tunnel
framing and still-encrypted sessions.

**Key exchange policy** (decided 2026-12-20, owner question 5), a per-surface setting in the safety group "Certificates
and cryptography":

| Surface | Default | Setting |
| --- | --- | --- |
| Outer tunnel | TLS 1.3, prefer hybrid X25519MLKEM768 | May be tightened to hybrid required |
| Inner session, our own clients (agent hosts, services) | TLS 1.3, hybrid required | Fixed |
| Inner session, browsers | As the management listener: TLS 1.3, hybrid first | As the management listener |

The relay-name certificate carries classical signatures until public authorities issue ML-DSA; the
challenge layer above is post-quantum already. The node names its key exchange groups explicitly
and never relies on a library default.

## Data out

Anything off site that holds a copy of a node's data is a reader with a cursor, not a destination
the node pushes to (decided 2026-12-20, owner question 1). One API, one set of rights, and no further outbox. The two exceptions are log destinations and the journal copy ([logging.md](logging.md)) and the copy of sealed history files and scheduled bundles to the archive target that the site names, its own or one that somebody else runs for it ([histories.md](histories.md)), which push.

| Data | Read through the link as | Resumes by |
| --- | --- | --- |
| Live values | The event stream or `kelva_watch` | Snapshot, then changes since the cursor |
| Alarms, cases, claims, deployments, audit | The event stream from the journal | The journal’s id and the last sequence number seen |
| History | The sealed-file manifest after a cursor; each file by digest | Manifest cursor; a half-fetched file restarts by byte range |
| Site model, settings, reports | Ordinary read operations | Revision numbers |
| Node log | `logs.read` by cursor and `logs.tail` on the event stream ([logging.md](logging.md)) | The log store's cursor |

A reader states its cursor on each read. The node keeps three health points for the link (AIO-382):
link state, path (QUIC or TCP), and, per paired off-site reader, how far its copy lags. A Node alarm
warns when a lag nears the retention of the hot store, the journal or the audit trail. Retention
still applies: a reader whose cursor falls past it starts again from a snapshot and the sealed files
still on the node, and the gap is recorded. Store-and-forward needs nothing more, since journal,
history and audit are already durable on the node.

**Deliveries are not copies.** A webhook, an alarm email or web push, a work item, an OpenADR report, the heartbeat and the morning brief each carry one event, act or report to a registered receiver: an Administrator registers webhooks, the OpenADR server and shared addresses, and each person registers their own address and browser subscriptions (an OpenADR program is enrolled in the published demand policy). None of them is a copy of node data, so none is a push exception; a receiver that wants a complete copy reads by cursor (AIO-828).

A **paired off-site reader** is a service principal or an agent that an Administrator registers as
an off-site copy of the node's data. The registration names it, the data it copies and its grant;
only registered readers get a lag point and the alarm. The same registration, as a **paired reader**, covers a reader over any road, on site included, such as a sample feed (amended 2026-12-21, AIO-320; [driver-model.md](driver-model.md), "Sample feeds after the first release"); an off-site copy is one kind of paired reader. Registering one needs the Administer access right ([settings-and-rights.md](settings-and-rights.md)).

## Control in

A write through the link is a write from origin remote, road `site-link`.

- **What "writes" covers.** The site setting "Writes through the site link" (settings group Remote
  access, off by default; it widens remote reach, so turning it on from any remote session, the link
  itself included, is refused) covers every act that changes equipment or the site, occupant
  requests apart (next item): point claims and
  overrides, device actions, test writes, drafts, publish and promotion, settings and authority
  changes, updates. With it off, road `site-link` reads what the grant allows, acknowledges, shelves
  and notes, trips a stop switch and ends access (the rights End access and End outside access,
  [settings-and-rights.md](settings-and-rights.md), “Ending access”), since lowering authority is
  never blocked. Unpairing, which narrows reach, also stays allowed. With it on, the
  remote ceiling of [remote-administration.md](remote-administration.md) applies to the road exactly as to the VPN roads, and
  that note's table has a `site-link` line saying so.
- **Occupant requests have their own setting.** "Occupant requests through the site link" (settings
  group Remote access, off by default; it widens remote reach, so it too is refused from any remote
  session) lets a tenant app off site submit and cancel the occupant request types the site has
  defined ([api-agent-interface.md](api-agent-interface.md), "Occupant request actions"), and opens
  no other write (owner, 2026-12-21, AIO-51). The rest of this item is the design lead's call
  (2026-12-21).
  - The app is a service whose grant holds Invoke on those types over named spaces and carries the
    remote flag. The request keeps its bound, its rate limits and the Request level, and Stop
    automation refuses it like any other.
  - The setting does not give the flag. An app run by a tenant or another firm is a service of an
    outside party, so it holds the flag only as
    [remote-administration.md](remote-administration.md), "Remote as a permission", allows an outside
    party. Without it the request is refused, whatever this setting says.
  - Neither setting implies the other: with writes on and this one off, an occupant request through
    the link is refused.
  - A request the node never received is not a request: neither the relay nor the node queues one. A
    request in place keeps its end when the link drops, and when this setting is turned off unless
    somebody with the right ends it ([after-hours-requests.md](after-hours-requests.md)).
  - Cases to test: this setting off while writes are on, refused; this setting turned on from a remote
    session, refused; a grant without the remote flag, refused; app B cancelling app A's request,
    refused for scope; any other write with only this setting on, refused.
- The floors of [remote-administration.md](remote-administration.md) stay whatever the setting: no Emergency, no restore, no
  rollback of an update; node settings, recovery and decommission at the console.
- Every check of [command-authority.md](command-authority.md) applies: right, level, bounds, write
  budget, qualification and both stop switches.
- An agent's write rides its lease. When the link drops the agent cannot renew, and the node
  releases the point by itself.
- A person's override placed through the link keeps its own end date when the link drops (decided
  2026-12-20, owner question 4). The node never releases a person's deliberate act because a network blinked.

## Behaviour on a bad network

The link task is a service in the sense of [supervision-recovery.md](supervision-recovery.md): it runs
on the service runtime, restarts in place after a back-off and is parked past its limit, and the
API's load shedding applies to sessions that arrive through it. The core runs on without it; it never
holds up a scan thread, a store writer, a lease timer or a release.

| Behaviour | Starting value | Why |
| --- | --- | --- |
| First try | QUIC; if no handshake within 500 ms, start the WebSocket path too and keep the first to finish | A blocked UDP path costs half a second, not a timeout |
| Back to QUIC | Retry QUIC every 10 minutes while on TCP; move only between sessions | TCP-only sites pay nothing |
| Keepalive | Every 15 s | Many small routers drop an idle UDP mapping after about 30 s |
| Idle timeout | 45 s without a packet | Three missed keepalives |
| Reconnect | 1 s, doubling to 5 minutes, with full jitter | A relay restart brings no thundering herd |
| Address change | QUIC connection migration; on TCP, reconnect | A DHCP renewal or a failover uplink keeps sessions on QUIC |
| 0-RTT | Off on both layers, outer tunnel and inner sessions | Replayable early data has no place on a path that carries commands |
| Streams accepted (amended 2026-12-22, AIO-1055) | 64 at once on the edge class, 128 on an industrial PC, 256 on a server. A quarter of them are entry places, and one client address that the relay reports has at most a quarter without a person's session. When they are full, the four rules of “Places for connections” say who gives way | Each is a connection with buffers of its own, which count in the API's memory ([api-agent-interface.md](api-agent-interface.md), “How the node serves a request”). Over HTTP/2 a browser needs one, so an office behind one NAT fits; one noisy client cannot crowd out the rest |
| Priority | Sessions and `/mcp`, then the event stream, then history files | A backfill never delays a click or a release |
| Bulk rate | Capped by a setting in the Remote access group, 25% of the measured path by default | The link shares the building's uplink |

QUIC's own flow control works per stream and per connection, so a slow reader stalls only its own
stream. On the WebSocket path the same flow control rides inside, with TCP's head-of-line blocking
across streams; the spike measures that cost. The link's memory counts in the line
"API, event stream, TLS, agents' route, web files" of [performance-budget.md](performance-budget.md),
"Edge memory, line by line".

## Agents over the link

The link adds no MCP surface. A remote agent host reaches the node's own `/mcp` through the relay
name as an inner session, origin remote and road `site-link`, and its grant needs the remote flag.
An agent that serves many sites is a standalone agent at each site, created by that site's
administrator with its own credential and grant; it never holds one credential across sites.
Watching is `kelva_watch` resumed by cursor, and a site whose link is down reads as unknown. See
[agent-experience.md](agent-experience.md), "Signing in" and "Agents off the site network".

## The self-hosted relay

The relay is open: a `kelva-relay` binary in this repository (decided 2026-12-20, owner question 7), the same code any
operator runs. It holds no site data and no session keys. It keeps a pairing record per node and routes
client connections by server name. The open relay serves one owner's sites; running many relays
behind a load balancer is not designed here.

## Exposure and the threat model

While a link is paired, the exposure statement gains these outbound rows, and the host firewall
profile allows exactly them, each through the egress guard:

| Destination | Port | Why |
| --- | --- | --- |
| The paired relay name | UDP 443 and TCP 443 | The tunnel |
| The ACME certificate authority the node uses | TCP 443 | Renewing the relay-name certificate |
| The Certificate Transparency monitor the node uses | TCP 443 | Watching for certificates issued for its name |
| The site's explicit web proxy, where one is named | Its port | All of the above when the site sends outbound traffic through a proxy |

A node behind a proxy reaches the authority and the monitor through that proxy. The threat model's section 6 requirements are met as follows:

| # | Met by |
| --- | --- |
| L1 | One outbound connection from the link task; no listener faces the internet |
| L2 | The relay copies streams and never terminates a client's TLS; our own clients pin the node's key; for browsers on a relay-domain name a certificate the node did not ask for is detected through Certificate Transparency (owner question 8) |
| L3 | The site-link listener, origin remote, road `site-link` |
| L4 | A second factor on every remote sign-in, already required |
| L5 | Unpaired by default; the remote flag and access windows of [remote-administration.md](remote-administration.md) |
| L6 | The pinned relay key and the signed challenges in both directions |
| L7 | `kelva-relay` meets the same checks |

## When it is built

After the first release (decided 2026-12-20). The spike (AIO-356) runs during v0.7.1 Commission, so the
relay can be built and measured before the node side starts (decided 2026-12-20, owner question 6). Build issues are cut
when the link is scheduled: the link task and pairing, the site-link listener and origin,
`kelva-relay`, the link health points (AIO-382) and the off-site lag alarm.

## Owner questions

| # | Question | Recommendation | Decision |
| --- | --- | --- | --- |
| 1 | How does data reach a copy off site? | The reader pulls through the link by cursor; the node reports the lag | Decided 2026-12-20, as recommended |
| 2 | What does the TCP fallback carry? | The same QUIC packets over one WebSocket; the spike confirms | Decided 2026-12-20, as recommended |
| 3 | Who pairs a node with a relay, and from where? | An Administrator on site, with a one-time code; a separate site-link key | Decided 2026-12-20, as recommended |
| 4 | What happens to a person's override placed through the link when it drops? | It keeps its own end date; agent writes release by lease | Decided 2026-12-20, as recommended |
| 5 | How strict is post-quantum key exchange? | Outer tunnel prefers hybrid; inner sessions between our own ends require it | Decided 2026-12-20, as recommended |
| 6 | When is the link built? | After the first release; the spike runs during v0.7.1 Commission | Decided 2026-12-20, as recommended |
| 7 | Where does the relay's code live? | In this repository, as the open `kelva-relay` binary | Decided 2026-12-20, as recommended |
| 8 | Is the relay operator's reach over browser sessions on a relay-domain name accepted? | Accept it: our own clients pin the node's key; a site's own name is optional | Decided 2026-12-20, as recommended |

## Sources

Read on 2026-12-20: quinn 0.11.12 and iroh 1.0.3 on docs.rs; the iroh 1.0 announcement (June
2026); the rustls manual at 0.23.49 and the 0.23.44 release notes (ML-DSA certificates verified by
default with the aws-lc-rs provider); wtransport 0.7; the IETF QUIC-LB draft 22 and the HTTP reverse
tunnel draft; RFC 8441; APNIC, *A QUIC progress report* (June 2025). Accepted notes at
`development` 3fa2233, with remote-administration.md, agent-experience.md and certificates-and-keys.md as merged on 2026-12-20.
